use std::collections::{BTreeMap, VecDeque};

use crate::command::{DecodeError, EncodeError, Endpoint, decode, encode_response};
use crate::notifications::{Frame, Pushed};
use crate::online::{BytesMethod, BytesPath, BytesRequest, ConnectionState, Online, OnlineError, RequestId, Status};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sent {
    pub id: RequestId,
    pub path: &'static str,
    pub body: Vec<u8>,
    pub timeout_ms: u32,
    pub frame: Frame,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SentBytes {
    pub id: RequestId,
    pub request: BytesRequest,
}

#[derive(Debug)]
struct Script {
    reply: Result<Vec<u8>, OnlineError>,
    after_polls: u32,
    pushed: Option<Vec<u8>>,
}

#[derive(Debug)]
struct Flight {
    reply: Option<Result<Vec<u8>, OnlineError>>,
    polls_left: u32,
    pushed: Option<Vec<u8>>,
}

#[derive(Debug)]
pub struct Scripted {
    state: ConnectionState,
    next: u64,
    scripts: BTreeMap<&'static str, VecDeque<Script>>,
    bytes_scripts: BTreeMap<(BytesMethod, BytesPath), VecDeque<Script>>,
    flights: BTreeMap<RequestId, Flight>,
    sent: Vec<Sent>,
    sent_bytes: Vec<SentBytes>,
    frame: Frame,
}

impl Default for Scripted {
    fn default() -> Self {
        Self::new()
    }
}

impl Scripted {
    pub fn new() -> Self {
        Self {
            state: ConnectionState::Online,
            next: 0,
            scripts: BTreeMap::new(),
            bytes_scripts: BTreeMap::new(),
            flights: BTreeMap::new(),
            sent: Vec::new(),
            sent_bytes: Vec::new(),
            frame: Frame::default(),
        }
    }

    pub fn set_state(&mut self, state: ConnectionState) {
        self.state = state;
    }

    pub fn answer<E: Endpoint>(&mut self, response: &E::Response, after_polls: u32) -> Result<(), EncodeError> {
        let bytes = encode_response::<E>(response)?;
        self.queue(E::PATH, Ok(bytes), after_polls);
        Ok(())
    }

    pub fn answer_pushed<E: Endpoint>(
        &mut self,
        response: &E::Response,
        pushed: &Pushed,
        after_polls: u32,
    ) -> Result<(), EncodeError> {
        let bytes = encode_response::<E>(response)?;
        let script = Script { reply: Ok(bytes), after_polls, pushed: Some(pushed.to_json()?) };
        self.scripts.entry(E::PATH).or_default().push_back(script);
        Ok(())
    }

    pub fn answer_raw_pushed<E: Endpoint>(
        &mut self,
        response: &E::Response,
        pushed: Vec<u8>,
        after_polls: u32,
    ) -> Result<(), EncodeError> {
        let bytes = encode_response::<E>(response)?;
        let script = Script { reply: Ok(bytes), after_polls, pushed: Some(pushed) };
        self.scripts.entry(E::PATH).or_default().push_back(script);
        Ok(())
    }

    pub fn frame(&self) -> Frame {
        self.frame
    }

    pub fn answer_bytes(&mut self, path: &'static str, bytes: Vec<u8>, after_polls: u32) {
        self.queue(path, Ok(bytes), after_polls);
    }

    pub fn fail(&mut self, path: &'static str, error: OnlineError, after_polls: u32) {
        self.queue(path, Err(error), after_polls);
    }

    fn queue(&mut self, path: &'static str, reply: Result<Vec<u8>, OnlineError>, after_polls: u32) {
        self.scripts.entry(path).or_default().push_back(Script { reply, after_polls, pushed: None });
    }

    pub fn reply_bytes(&mut self, method: BytesMethod, path: &BytesPath, bytes: Vec<u8>, after_polls: u32) {
        let script = Script { reply: Ok(bytes), after_polls, pushed: None };
        self.bytes_scripts.entry((method, path.clone())).or_default().push_back(script);
    }

    pub fn fail_bytes(&mut self, method: BytesMethod, path: &BytesPath, error: OnlineError, after_polls: u32) {
        let script = Script { reply: Err(error), after_polls, pushed: None };
        self.bytes_scripts.entry((method, path.clone())).or_default().push_back(script);
    }

    pub fn sent(&self) -> &[Sent] {
        &self.sent
    }

    pub fn sent_bytes(&self) -> &[SentBytes] {
        &self.sent_bytes
    }

    pub fn sent_request<E: Endpoint>(&self, index: usize) -> Option<Result<E::Request, DecodeError>> {
        let sent = self.sent.get(index).filter(|sent| sent.path == E::PATH)?;
        Some(decode(&sent.body, E::MAX_REQUEST_BYTES))
    }

    pub fn in_flight(&self) -> usize {
        self.flights.len()
    }

    pub fn unused_scripts(&self) -> usize {
        self.scripts.values().chain(self.bytes_scripts.values()).map(VecDeque::len).sum()
    }

    fn next_id(&mut self) -> RequestId {
        let id = RequestId::new(self.next);
        self.next = self.next.wrapping_add(1);
        id
    }

    fn flight(&self, script: Option<Script>) -> Flight {
        if !matches!(self.state, ConnectionState::Online | ConnectionState::Connecting) {
            return Flight { reply: Some(Err(OnlineError::Offline)), polls_left: 0, pushed: None };
        }
        match script {
            Some(script) => Flight { reply: Some(script.reply), polls_left: script.after_polls, pushed: script.pushed },
            None => Flight { reply: None, polls_left: 0, pushed: None },
        }
    }

    fn takes_scripts(&self) -> bool {
        matches!(self.state, ConnectionState::Online | ConnectionState::Connecting)
    }
}

impl Online for Scripted {
    fn state(&self) -> ConnectionState {
        self.state
    }

    fn send(&mut self, path: &'static str, body: Vec<u8>, timeout_ms: u32) -> RequestId {
        let id = self.next_id();
        self.sent.push(Sent { id, path, body, timeout_ms, frame: self.frame });
        let script = if self.takes_scripts() { self.scripts.get_mut(path).and_then(VecDeque::pop_front) } else { None };
        let flight = self.flight(script);
        self.flights.insert(id, flight);
        id
    }

    fn send_bytes(&mut self, request: BytesRequest) -> RequestId {
        let id = self.next_id();
        let key = (request.method, request.path.clone());
        let script =
            if self.takes_scripts() { self.bytes_scripts.get_mut(&key).and_then(VecDeque::pop_front) } else { None };
        let mut flight = self.flight(script);
        if let Some(Ok(bytes)) = &flight.reply
            && bytes.len() > request.max_answer
        {
            let why = format!("an answer of {} bytes where at most {} are taken", bytes.len(), request.max_answer);
            flight.reply = Some(Err(OnlineError::InvalidAnswer(why)));
        }
        self.sent_bytes.push(SentBytes { id, request });
        self.flights.insert(id, flight);
        id
    }

    fn poll(&mut self, id: RequestId) -> Status<Vec<u8>> {
        let Some(flight) = self.flights.get_mut(&id) else {
            return Status::Ready(Err(OnlineError::UnknownRequest));
        };
        if flight.reply.is_none() {
            return Status::Pending;
        }
        if flight.polls_left > 0 {
            flight.polls_left -= 1;
            return Status::Pending;
        }
        if flight.pushed.is_some() {
            return Status::Pending;
        }
        match self.flights.remove(&id).and_then(|flight| flight.reply) {
            Some(reply) => Status::Ready(reply),
            None => Status::Ready(Err(OnlineError::UnknownRequest)),
        }
    }

    fn cancel(&mut self, id: RequestId) {
        self.flights.remove(&id);
    }

    fn set_frame(&mut self, frame: Frame) {
        self.frame = frame;
    }

    fn take_pushed(&mut self) -> Vec<Vec<u8>> {
        let came = self.flights.values_mut().filter(|f| f.reply.is_some() && f.polls_left == 0);
        came.filter_map(|f| f.pushed.take()).collect()
    }
}

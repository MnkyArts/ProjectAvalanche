use std::collections::BTreeMap;
use std::time::Duration;

use ssx_ridernet_proto::notifications::{self, Frame};
use ssx_ridernet_proto::online::{BytesMethod, BytesRequest, ConnectionState, Online, OnlineError, RequestId, Status};

use crate::client::{Client, Failure, Handle, MAX_BODY, Method};
use crate::state::State;

#[derive(Default)]
pub(crate) struct Flights {
    next: u64,
    handles: BTreeMap<RequestId, Flight>,
    frame: Frame,
}

enum Flight {
    Flying(Handle<Vec<u8>>),
    Came(Result<Vec<u8>, Failure>, Option<Vec<u8>>),
}

impl Flights {
    fn add(&mut self, handle: Handle<Vec<u8>>) -> RequestId {
        let id = RequestId::new(self.next);
        self.next = self.next.wrapping_add(1);
        self.handles.insert(id, Flight::Flying(handle));
        id
    }

    fn came(flight: &mut Flight) -> Option<Result<Vec<u8>, Failure>> {
        let Flight::Flying(handle) = flight else { return None };
        let outcome = handle.poll()?;
        match handle.take_pushed() {
            None => Some(outcome),
            Some(part) => {
                *flight = Flight::Came(outcome, Some(part));
                None
            }
        }
    }

    fn take_pushed(&mut self) -> Vec<Vec<u8>> {
        let mut parts = Vec::new();
        for flight in self.handles.values_mut() {
            if let Some(outcome) = Self::came(flight) {
                *flight = Flight::Came(outcome, None);
            }
            if let Flight::Came(_, part) = flight
                && let Some(part) = part.take()
            {
                parts.push(part);
            }
        }
        parts
    }
}

pub fn connection_state(state: State) -> ConnectionState {
    match state {
        State::SignedOut => ConnectionState::NotSignedIn,
        State::Connecting => ConnectionState::Connecting,
        State::Online => ConnectionState::Online,
        State::Unreachable { .. } => ConnectionState::Unreachable,
    }
}

pub fn online_error(failure: Failure) -> OnlineError {
    match failure {
        Failure::SignedOut | Failure::Offline { .. } | Failure::Unreachable(_) | Failure::Busy => OnlineError::Offline,
        Failure::TimedOut => OnlineError::TimedOut,
        Failure::Refused { answer, .. } => OnlineError::Refused(answer),
        Failure::Malformed(why) => OnlineError::InvalidAnswer(why),
        Failure::Invalid(why) => OnlineError::InvalidAnswer(format!("the request could not be made: {why}")),
    }
}

fn method(method: BytesMethod) -> Method {
    match method {
        BytesMethod::Get => Method::Get,
        BytesMethod::Post => Method::Post,
        BytesMethod::Put => Method::Put,
        BytesMethod::Delete => Method::Delete,
    }
}

impl Client {
    pub fn in_flight(&self) -> usize {
        self.flights.handles.len()
    }
}

impl Online for Client {
    fn state(&self) -> ConnectionState {
        connection_state(Client::state(self))
    }

    fn send(&mut self, path: &'static str, body: Vec<u8>, timeout_ms: u32) -> RequestId {
        let frame = if path == notifications::PATH { None } else { self.flights.frame.header() };
        let handle = self.submit_framed(path, body, MAX_BODY, Duration::from_millis(timeout_ms.into()), frame);
        self.flights.add(handle)
    }

    fn send_bytes(&mut self, request: BytesRequest) -> RequestId {
        let idle = Duration::from_millis(request.idle_ms.into());
        let handle =
            self.submit_transfer(method(request.method), request.path.as_str(), request.body, request.max_answer, idle);
        self.flights.add(handle)
    }

    fn poll(&mut self, id: RequestId) -> Status<Vec<u8>> {
        let Some(flight) = self.flights.handles.get_mut(&id) else {
            return Status::Ready(Err(OnlineError::UnknownRequest));
        };
        if let Some(outcome) = Flights::came(flight) {
            self.flights.handles.remove(&id);
            return Status::Ready(outcome.map_err(online_error));
        }
        match self.flights.handles.remove(&id) {
            Some(Flight::Came(outcome, None)) => Status::Ready(outcome.map_err(online_error)),
            Some(waiting) => {
                self.flights.handles.insert(id, waiting);
                Status::Pending
            }
            None => Status::Ready(Err(OnlineError::UnknownRequest)),
        }
    }

    fn cancel(&mut self, id: RequestId) {
        self.flights.handles.remove(&id);
    }

    fn set_frame(&mut self, frame: Frame) {
        self.flights.frame = frame;
    }

    fn take_pushed(&mut self) -> Vec<Vec<u8>> {
        self.flights.take_pushed()
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod transfers;

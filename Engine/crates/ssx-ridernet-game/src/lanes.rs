use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use ssx_ridernet_proto::notifications;
use ssx_ridernet_proto::online::{BytesRequest, ConnectionState, Frame, Online, OnlineError, RequestId, Status};

// PORT(choice): 1 s, some 60 frames: the client ends a command at its timeout, and its caller takes that end within
// a frame. The console's one Blaze connection kept the order itself, with nothing to wait for.
const SLACK: Duration = Duration::from_secs(1);

pub struct Lanes {
    commands: Box<dyn Online>,
    polls: Box<dyn Online>,
    next: u64,
    flights: BTreeMap<RequestId, Flight>,
}

enum Flight {
    Command { inner: RequestId, until: Instant },
    Bytes { inner: RequestId },
    Poll { inner: RequestId, came: Option<Came> },
}

struct Came {
    answer: Result<Vec<u8>, OnlineError>,
    waiting: BTreeSet<RequestId>,
}

impl Lanes {
    pub fn new(commands: Box<dyn Online>, polls: Box<dyn Online>) -> Self {
        Self { commands, polls, next: 0, flights: BTreeMap::new() }
    }

    fn id(&mut self) -> RequestId {
        self.next += 1;
        RequestId::new(self.next)
    }

    fn before(&self, now: Instant) -> BTreeSet<RequestId> {
        let commands = self.flights.iter().filter_map(|(id, flight)| match flight {
            Flight::Command { until, .. } if *until > now => Some(*id),
            _ => None,
        });
        commands.collect()
    }

    fn poll_answer(&mut self, id: RequestId, inner: RequestId) -> Status<Vec<u8>> {
        let now = Instant::now();
        let waiting_for = self.before(now);
        let Some(Flight::Poll { came, .. }) = self.flights.get_mut(&id) else {
            return Status::Ready(Err(OnlineError::UnknownRequest));
        };
        if came.is_none() {
            match self.polls.poll(inner) {
                Status::Pending => return Status::Pending,
                Status::Ready(answer) => *came = Some(Came { answer, waiting: waiting_for.clone() }),
            }
        }
        let Some(Came { waiting, .. }) = came.as_mut() else { return Status::Pending };
        waiting.retain(|command| waiting_for.contains(command));
        if !waiting.is_empty() {
            return Status::Pending;
        }
        match self.flights.remove(&id) {
            Some(Flight::Poll { came: Some(Came { answer, .. }), .. }) => Status::Ready(answer),
            _ => Status::Ready(Err(OnlineError::UnknownRequest)),
        }
    }
}

impl Online for Lanes {
    fn state(&self) -> ConnectionState {
        self.commands.state()
    }

    fn send(&mut self, path: &'static str, body: Vec<u8>, timeout_ms: u32) -> RequestId {
        let id = self.id();
        let flight = if path == notifications::PATH {
            Flight::Poll { inner: self.polls.send(path, body, timeout_ms), came: None }
        } else {
            let until = Instant::now() + Duration::from_millis(timeout_ms.into()) + SLACK;
            Flight::Command { inner: self.commands.send(path, body, timeout_ms), until }
        };
        self.flights.insert(id, flight);
        id
    }

    fn send_bytes(&mut self, request: BytesRequest) -> RequestId {
        let id = self.id();
        let inner = self.commands.send_bytes(request);
        self.flights.insert(id, Flight::Bytes { inner });
        id
    }

    fn poll(&mut self, id: RequestId) -> Status<Vec<u8>> {
        let status = match self.flights.get(&id) {
            None => return Status::Ready(Err(OnlineError::UnknownRequest)),
            Some(Flight::Command { inner, .. }) | Some(Flight::Bytes { inner }) => self.commands.poll(*inner),
            Some(Flight::Poll { inner, .. }) => return self.poll_answer(id, *inner),
        };
        if matches!(status, Status::Ready(_)) {
            self.flights.remove(&id);
        }
        status
    }

    fn cancel(&mut self, id: RequestId) {
        match self.flights.remove(&id) {
            Some(Flight::Command { inner, .. }) | Some(Flight::Bytes { inner }) => self.commands.cancel(inner),
            Some(Flight::Poll { inner, came: None }) => self.polls.cancel(inner),
            Some(Flight::Poll { came: Some(_), .. }) | None => {}
        }
    }

    fn set_frame(&mut self, frame: Frame) {
        self.commands.set_frame(frame);
    }

    fn take_pushed(&mut self) -> Vec<Vec<u8>> {
        self.commands.take_pushed()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::{Arc, Mutex, PoisonError};
    use std::time::Instant;

    use ssx_ridernet_proto::activityfeed::PeekWhileOut;
    use ssx_ridernet_proto::gamereporting::ResultNotification;
    use ssx_ridernet_proto::locker::ContentId;
    use ssx_ridernet_proto::notifications::{
        self, Frame, MAX_WAIT_MS, Notification, Poll, PollAnswer, PollRequest, Pushed, Queued,
    };
    use ssx_ridernet_proto::online::{
        BytesMethod, BytesPath, BytesRequest, ConnectionState, Online, OnlineError, RequestId, Status,
    };
    use ssx_ridernet_proto::{Endpoint, decode_request, encode_response};
    use ssx_ui::game::notifications::{Lane, Notifications, Poller};

    use super::Lanes;

    #[derive(Clone, Default)]
    struct Wire(Arc<Mutex<State>>);

    #[derive(Default)]
    struct State {
        sent: Vec<(RequestId, &'static str, Vec<u8>)>,
        flights: BTreeMap<RequestId, Reply>,
        frame: Frame,
        next: u64,
    }

    #[derive(Default)]
    struct Reply {
        answer: Option<Result<Vec<u8>, OnlineError>>,
        pushed: Option<Vec<u8>>,
    }

    impl Wire {
        fn lock(&self) -> std::sync::MutexGuard<'_, State> {
            self.0.lock().unwrap_or_else(PoisonError::into_inner)
        }

        fn answer(&self, n: usize, answer: Vec<u8>, pushed: Option<Vec<u8>>) {
            let mut state = self.lock();
            let id = state.sent[n].0;
            state.flights.insert(id, Reply { answer: Some(Ok(answer)), pushed });
        }

        fn sent(&self) -> Vec<&'static str> {
            self.lock().sent.iter().map(|(_, path, _)| *path).collect()
        }

        fn body(&self, n: usize) -> Vec<u8> {
            self.lock().sent[n].2.clone()
        }

        fn in_flight(&self) -> usize {
            self.lock().flights.len()
        }
    }

    impl Online for Wire {
        fn state(&self) -> ConnectionState {
            ConnectionState::Online
        }

        fn send(&mut self, path: &'static str, body: Vec<u8>, _timeout_ms: u32) -> RequestId {
            let mut state = self.lock();
            state.next += 1;
            let id = RequestId::new(state.next);
            state.sent.push((id, path, body));
            state.flights.insert(id, Reply::default());
            id
        }

        fn send_bytes(&mut self, request: BytesRequest) -> RequestId {
            self.send("bytes", request.body.unwrap_or_default(), request.idle_ms)
        }

        fn poll(&mut self, id: RequestId) -> Status<Vec<u8>> {
            let mut state = self.lock();
            match state.flights.get(&id) {
                None => Status::Ready(Err(OnlineError::UnknownRequest)),
                Some(Reply { answer: None, .. }) | Some(Reply { pushed: Some(_), .. }) => Status::Pending,
                Some(Reply { answer: Some(_), pushed: None }) => match state.flights.remove(&id) {
                    Some(Reply { answer: Some(answer), .. }) => Status::Ready(answer),
                    _ => Status::Ready(Err(OnlineError::UnknownRequest)),
                },
            }
        }

        fn cancel(&mut self, id: RequestId) {
            self.lock().flights.remove(&id);
        }

        fn set_frame(&mut self, frame: Frame) {
            self.lock().frame = frame;
        }

        fn take_pushed(&mut self) -> Vec<Vec<u8>> {
            let mut state = self.lock();
            let came = state.flights.values_mut().filter(|reply| reply.answer.is_some());
            came.filter_map(|reply| reply.pushed.take()).collect()
        }
    }

    fn lanes() -> (Lanes, Wire, Wire) {
        let (commands, polls) = (Wire::default(), Wire::default());
        (Lanes::new(Box::new(commands.clone()), Box::new(polls.clone())), commands, polls)
    }

    fn result(error: i32) -> Notification {
        Notification::ReportResult(ResultNotification { error })
    }

    fn queued(items: &[(u64, i32)]) -> Vec<Queued> {
        items.iter().map(|(seq, error)| Queued { seq: *seq, notification: result(*error) }).collect()
    }

    fn poll_answer(items: &[(u64, i32)]) -> Vec<u8> {
        let answer = PollAnswer { items: queued(items), next_poll_ms: 0, connection: 7 };
        encode_response::<Poll>(&answer).expect("an answer the service writes")
    }

    fn pushed(items: &[(u64, i32)]) -> Vec<u8> {
        Pushed { items: queued(items) }.to_json().expect("a part the service writes")
    }

    const COMMAND: &str = PeekWhileOut::PATH;

    #[test]
    fn a_command_never_waits_behind_a_held_poll_and_a_poll_s_answer_waits_for_the_commands_sent_before_it() {
        let (mut lanes, commands, polls) = lanes();
        let poll = lanes.send(notifications::PATH, b"{}".to_vec(), Poll::TIMEOUT_MS);
        let a = lanes.send(COMMAND, b"{}".to_vec(), 10_000);
        assert_eq!((polls.sent(), commands.sent()), (vec![notifications::PATH], vec![COMMAND]), "each on its lane");
        commands.answer(0, b"a".to_vec(), None);
        assert_eq!(lanes.poll(a), Status::Ready(Ok(b"a".to_vec())));
        assert_eq!(lanes.poll(poll), Status::Pending);
        let b = lanes.send(COMMAND, b"{}".to_vec(), 10_000);
        polls.answer(0, b"p".to_vec(), None);
        assert_eq!(lanes.poll(poll), Status::Pending);
        let c = lanes.send(COMMAND, b"{}".to_vec(), 10_000);
        commands.answer(1, b"b".to_vec(), None);
        assert_eq!(lanes.poll(poll), Status::Pending, "came, but not yet taken by its caller");
        assert_eq!(lanes.poll(b), Status::Ready(Ok(b"b".to_vec())));
        assert_eq!(lanes.poll(poll), Status::Ready(Ok(b"p".to_vec())), "a command sent after it is not waited for");
        assert_eq!(lanes.poll(c), Status::Pending);
        let path = BytesPath::locker_content(ContentId::new(1).expect("an id"));
        let request = BytesRequest { method: BytesMethod::Get, path, body: None, max_answer: 16, idle_ms: 5_000 };
        let bytes = lanes.send_bytes(request);
        let poll = lanes.send(notifications::PATH, b"{}".to_vec(), Poll::TIMEOUT_MS);
        polls.answer(1, b"q".to_vec(), None);
        assert_eq!(lanes.poll(poll), Status::Pending, "c is in flight");
        lanes.cancel(c);
        assert_eq!(lanes.poll(poll), Status::Ready(Ok(b"q".to_vec())));
        assert_eq!(lanes.poll(bytes), Status::Pending);
        assert_eq!(commands.in_flight(), 1, "the cancel reached the commands' lane");
        let poll = lanes.send(notifications::PATH, b"{}".to_vec(), Poll::TIMEOUT_MS);
        lanes.cancel(poll);
        assert_eq!((polls.in_flight(), lanes.poll(poll)), (0, Status::Ready(Err(OnlineError::UnknownRequest))));
        let frame = Frame { connection: 7, ack: 3 };
        lanes.set_frame(frame);
        assert_eq!((commands.lock().frame, polls.lock().frame), (frame, Frame::default()));
    }

    #[test]
    fn a_notification_comes_once_whichever_lane_brings_it_first_and_ahead_of_the_answers_after_it() {
        let notifications = Notifications::default();
        let mut taken = notifications.subscribe(Lane::REPORT_RESULT);
        let (mut lanes, commands, polls) = lanes();
        let mut poller = Poller::held();
        let now = Instant::now();
        assert_eq!(poller.update(&mut lanes, true, now, &notifications), None);
        let first: PollRequest = decode_request::<Poll>(&polls.body(0)).expect("a poll");
        assert_eq!((first.ack, first.wait_ms), (0, MAX_WAIT_MS), "held, on the polls' lane");
        let command = lanes.send(COMMAND, b"{}".to_vec(), 10_000);
        commands.answer(0, b"{}".to_vec(), Some(pushed(&[(1, 1)])));
        polls.answer(0, poll_answer(&[(1, 1), (2, 2)]), None);
        assert_eq!(poller.update(&mut lanes, true, now, &notifications), None);
        assert_eq!(taken.take(), Some(result(1)), "the pushed part first");
        assert_eq!(taken.take(), None, "the poll's answer waits for the command sent before it");
        assert_eq!(lanes.poll(command), Status::Ready(Ok(b"{}".to_vec())));
        assert_eq!(poller.update(&mut lanes, true, now, &notifications), None);
        assert_eq!((taken.take(), taken.take()), (Some(result(2)), None), "1 came on the commands' lane: once");
        let second: PollRequest = decode_request::<Poll>(&polls.body(1)).expect("a poll");
        assert_eq!((second.ack, second.connection), (2, 7));
        polls.answer(1, poll_answer(&[(3, 3)]), None);
        assert_eq!(poller.update(&mut lanes, true, now, &notifications), None);
        assert_eq!((taken.take(), taken.take()), (Some(result(3)), None));
        let command = lanes.send(COMMAND, b"{}".to_vec(), 10_000);
        commands.answer(1, b"{}".to_vec(), Some(pushed(&[(3, 3), (4, 4)])));
        assert_eq!(poller.update(&mut lanes, true, now, &notifications), None);
        assert_eq!((taken.take(), taken.take()), (Some(result(4)), None), "3 came on the polls' lane: once");
        assert_eq!(lanes.poll(command), Status::Ready(Ok(b"{}".to_vec())));
        assert_eq!(poller.taken(), 4);
    }
}

use std::collections::BTreeMap;
use std::fmt;

use crate::online::{BytesRequest, ConnectionState, Frame, Offline, Online, RequestId, Status};

pub struct Switch {
    current: (u64, Box<dyn Online>),
    retired: BTreeMap<u64, Box<dyn Online>>,
    routes: BTreeMap<RequestId, (u64, RequestId)>,
    next: u64,
}

impl Default for Switch {
    fn default() -> Self {
        Self::new(Box::new(Offline::default()))
    }
}

impl fmt::Debug for Switch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Switch")
            .field("state", &self.current.1.state())
            .field("generation", &self.current.0)
            .field("retired", &self.retired.len())
            .field("in_flight", &self.routes.len())
            .finish()
    }
}

impl Switch {
    pub fn new(transport: Box<dyn Online>) -> Self {
        Self { current: (0, transport), retired: BTreeMap::new(), routes: BTreeMap::new(), next: 0 }
    }

    pub fn replace(&mut self, transport: Box<dyn Online>) {
        let generation = self.current.0.wrapping_add(1);
        let (old_generation, old) = std::mem::replace(&mut self.current, (generation, transport));
        if self.routes.values().any(|(g, _)| *g == old_generation) {
            self.retired.insert(old_generation, old);
        }
    }

    pub fn in_flight(&self) -> usize {
        self.routes.len()
    }

    pub fn retired(&self) -> usize {
        self.retired.len()
    }

    fn route(&mut self, generation: u64, inner: RequestId) -> RequestId {
        let id = RequestId::new(self.next);
        self.next = self.next.wrapping_add(1);
        self.routes.insert(id, (generation, inner));
        id
    }

    fn transport(&mut self, generation: u64) -> Option<&mut Box<dyn Online>> {
        if generation == self.current.0 { Some(&mut self.current.1) } else { self.retired.get_mut(&generation) }
    }

    fn settle(&mut self, generation: u64) {
        if generation != self.current.0 && !self.routes.values().any(|(g, _)| *g == generation) {
            self.retired.remove(&generation);
        }
    }
}

impl Online for Switch {
    fn state(&self) -> ConnectionState {
        self.current.1.state()
    }

    fn send(&mut self, path: &'static str, body: Vec<u8>, timeout_ms: u32) -> RequestId {
        let inner = self.current.1.send(path, body, timeout_ms);
        self.route(self.current.0, inner)
    }

    fn send_bytes(&mut self, request: BytesRequest) -> RequestId {
        let inner = self.current.1.send_bytes(request);
        self.route(self.current.0, inner)
    }

    fn poll(&mut self, id: RequestId) -> Status<Vec<u8>> {
        let Some(&(generation, inner)) = self.routes.get(&id) else {
            return Status::Ready(Err(crate::online::OnlineError::UnknownRequest));
        };
        let status = match self.transport(generation) {
            Some(transport) => transport.poll(inner),
            None => Status::Ready(Err(crate::online::OnlineError::UnknownRequest)),
        };
        if matches!(status, Status::Ready(_)) {
            self.routes.remove(&id);
            self.settle(generation);
        }
        status
    }

    fn cancel(&mut self, id: RequestId) {
        let Some((generation, inner)) = self.routes.remove(&id) else { return };
        if let Some(transport) = self.transport(generation) {
            transport.cancel(inner);
        }
        self.settle(generation);
    }

    fn set_frame(&mut self, frame: Frame) {
        self.current.1.set_frame(frame);
    }

    fn take_pushed(&mut self) -> Vec<Vec<u8>> {
        for retired in self.retired.values_mut() {
            let _ = retired.take_pushed();
        }
        self.current.1.take_pushed()
    }
}

use std::collections::{BTreeSet, VecDeque};

use super::{Data, KIND_PORT, Notifications, QUEUE_LIMIT, Record};

#[cfg(test)]
mod tests;

pub type Test<'a> = dyn FnMut(&Record) -> Result<bool, &'static str> + 'a;

pub fn asked(kind: u32, all: bool) -> bool {
    all || matches!(kind, 7 | 0xE | 0x10 | 0x14 | 0x17 | KIND_PORT)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum At {
    Sentinel,
    Node(usize),
}

impl Notifications {
    pub fn queued(&self) -> &VecDeque<Record> {
        &self.queue
    }

    pub fn add(&mut self, mut r: Record, hidden: &BTreeSet<u64>) -> bool {
        r.head.id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        if hidden.contains(&r.sender) {
            return false;
        }
        if let (0xA, Data::LiveEvent { event }) = (r.head.kind, &r.data) {
            let event = *event;
            self.queue
                .retain(|q| !(q.head.kind == 0xA && matches!(q.data, Data::LiveEvent { event: e } if e == event)));
        }
        self.queue.push_back(r);
        self.queue.make_contiguous().sort_by_key(|q| q.time);
        if self.queue.len() == QUEUE_LIMIT {
            self.queue.pop_back();
        }
        true
    }

    pub fn cleanup(&mut self, gate: &mut Test<'_>, notes: &mut Vec<String>) {
        let mut at = At::Sentinel;
        while !self.queue.is_empty() {
            let e = match at {
                At::Sentinel => self.queue.len() - 1,
                At::Node(i) => i - 1,
            };
            let r = &self.queue[e];
            match gate(r) {
                Ok(true) => at = At::Node(e),
                Ok(false) => {
                    notes.push(format!("notification {} (type {:#x}) unlinked by 0x82459E20", r.head.id, r.head.kind));
                    self.queue.remove(e);
                    at = if e == 0 { At::Sentinel } else { At::Node(e - 1) };
                }
                Err(why) => {
                    notes.push(format!("notification {} (type {:#x}) kept untested: {why}", r.head.id, r.head.kind));
                    at = At::Node(e);
                }
            }
            if at == At::Node(0) {
                break;
            }
        }
    }

    pub fn count(&mut self, gate: &mut Test<'_>, notes: &mut Vec<String>) -> usize {
        self.cleanup(gate, notes);
        self.queue.len()
    }

    pub fn publish(
        &mut self,
        all: bool,
        gate: &mut Test<'_>,
        select: &mut Test<'_>,
        notes: &mut Vec<String>,
    ) -> Option<Record> {
        self.cleanup(gate, notes);
        let mut shown = None;
        for r in &self.queue {
            if !asked(r.head.kind, all) {
                continue;
            }
            match select(r) {
                Ok(true) => {
                    shown = Some(r.clone());
                    break;
                }
                Ok(false) => {}
                Err(why) => notes.push(format!("notification {} not selectable: {why}", r.head.id)),
            }
        }
        let shown = shown?;
        if let Some(head) = self.queue.pop_front()
            && head.head.id != shown.head.id
        {
            notes.push(format!(
                "notification {} (the head) unlinked by 0x82459EA8, {} shown",
                head.head.id, shown.head.id
            ));
        }
        Some(shown)
    }
}

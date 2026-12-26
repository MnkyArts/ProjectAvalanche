use std::collections::BTreeSet;

use ssx_ridernet_proto::geocache::{AddGeoCacheRecord, ItemsRequest, MAX_ITEMS};
use ssx_ridernet_proto::online::{self, Status};

use super::{GeoCache, Parts};

const CHUNK: usize = MAX_ITEMS;

impl GeoCache {
    pub fn add_record(&mut self, p: &mut Parts<'_>, item: u32) {
        if !p.connected {
            self.queued_items.insert(item);
            self.notes.push(format!("geocache: the geotag item {item:#010x} kept for the connection (0x8241ACE8)"));
            return;
        }
        self.updated = false;
        self.send_records(p, vec![item]);
    }

    pub fn queued_items(&self) -> &BTreeSet<u32> {
        &self.queued_items
    }

    pub fn records_in_flight(&self) -> usize {
        self.records.len()
    }

    pub(super) fn connection_started(&mut self, p: &mut Parts<'_>) {
        if !self.dirty {
            return;
        }
        if self.queued_items.is_empty() {
            self.send_updates(p);
            return;
        }
        let items: Vec<u32> = std::mem::take(&mut self.queued_items).into_iter().collect();
        // PORT(choice): the queued ids go in requests of at most 100 (the proto's bound on CLST, which the service
        // keeps as the most geotag items it holds for a player), all sent together, each answered as the one; the
        // console sent the whole set in one request.
        for chunk in items.chunks(CHUNK) {
            self.send_records(p, chunk.to_vec());
        }
    }

    fn send_records(&mut self, p: &mut Parts<'_>, items: Vec<u32>) {
        let count = items.len();
        match online::send::<AddGeoCacheRecord>(p.online, &ItemsRequest { items }) {
            Ok(sent) => self.records.push(sent),
            Err(e) => self.notes.push(format!("geocache: {count} geotag item(s) not sent: {e}")),
        }
    }

    pub(super) fn poll_records(&mut self, p: &mut Parts<'_>) {
        let mut i = 0;
        while i < self.records.len() {
            match self.records[i].poll(p.online) {
                Status::Pending => i += 1,
                Status::Ready(end) => {
                    let _answered = self.records.remove(i);
                    match end {
                        Ok(_) => self.send_updates(p),
                        Err(e) => self.notes.push(format!("geocache: AddGeoCacheRecord not answered: {e}")),
                    }
                }
            }
        }
    }
}

use ssx_ridernet_proto::liveevents::EventId;

use crate::game::economy::mainmenu::Summary;
use crate::game::liveevents::cache::{EventCache, presentation};

pub const MAX_ENTRIES: usize = 25;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Event(EventId),
    Offer(u32),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: u32,
    pub image: String,
    pub description: String,
    pub kind: Kind,
}

#[derive(Clone, Debug, Default)]
pub struct Sponsored {
    entries: Vec<Entry>,
    dirty: bool,
    counter: u32,
}

impl Sponsored {
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    fn add(&mut self, image: String, description: String, kind: Kind) {
        let id = self.counter;
        self.counter = self.counter.wrapping_add(1);
        if self.entries.len() < MAX_ENTRIES {
            self.entries.push(Entry { id, image, description, kind });
        }
    }

    pub fn data_changed(&mut self, cache: &EventCache, description: &str) {
        let default = presentation::key(presentation::DEFAULT);
        let mut ids: Vec<EventId> = if cache.answered {
            cache.entries.iter().filter(|e| presentation::key(&e.presentation) != default).map(|e| e.event).collect()
        } else {
            Vec::new()
        };
        for i in (0..self.entries.len()).rev() {
            let Kind::Event(event) = self.entries[i].kind else { continue };
            if let Some(at) = ids.iter().rposition(|&id| id == event) {
                ids.remove(at);
            } else {
                self.entries.remove(i);
                self.dirty = true;
            }
        }
        for event in ids {
            self.add(String::new(), String::new(), Kind::Event(event));
            self.dirty = true;
        }
        let mut i = 0;
        while i < self.entries.len() {
            let Kind::Event(event) = self.entries[i].kind else {
                i += 1;
                continue;
            };
            match cache.get(event).and_then(|e| cache.presentations.get(&e.presentation)) {
                Some(images) => {
                    let e = &mut self.entries[i];
                    e.image.clone_from(&images.billboard);
                    description.clone_into(&mut e.description);
                    i += 1;
                }
                None => {
                    self.entries.remove(i);
                    self.dirty = true;
                }
            }
        }
    }

    pub fn offers(&mut self, summaries: &[Summary], base: &str) {
        self.dirty = true;
        self.entries.retain(|e| !matches!(e.kind, Kind::Offer(_)));
        for s in summaries {
            // PORT(choice): the row's strings are UTF-8 text; an imageUrl the entry's 0x20-byte field cut inside a
            // character (0x82FEE5E0 keeps 31 bytes) shows U+FFFD for the cut bytes. The console's string kept them.
            let image = format!("{base}{}", String::from_utf8_lossy(&s.image));
            self.add(image, s.text.clone(), Kind::Offer(s.id));
        }
    }

    pub fn find(&self, id: u32) -> Option<&Entry> {
        let at = self.entries.partition_point(|e| e.id < id);
        self.entries.get(at).filter(|e| e.id == id)
    }
}

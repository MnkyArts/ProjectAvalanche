use std::collections::{BTreeMap, BTreeSet};

use ssx_ridernet_proto::liveevents::{GetPresentationInformation, Presentation, PresentationRequest};
use ssx_ridernet_proto::online::{self, Online, OnlineError, Pending, Status};

pub const DEFAULT: &str = "default";

// PORT(choice): at most one presentation a cached event and the sign-in's "default" (`MAX_ENTRIES` + 1), mapped
// or asked: before a new id is mapped, the ids no entry names (but "default") are dropped, and an id beyond the
// limit is not taken (a note says so). The console's map +0x10 (a sorted vector keyed by the id's hash) grew
// without a limit and nothing emptied it (0x82413608 leaves it).
pub const MAX_PRESENTATIONS: usize = super::MAX_ENTRIES + 1;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Images {
    pub icon: String,
    pub billboard: String,
}

#[derive(Debug, Default)]
pub struct Presentations {
    map: BTreeMap<u32, Images>,
    reqs: Vec<(Pending<GetPresentationInformation>, PresentationRequest)>,
    pub notes: Vec<String>,
}

pub fn key(id: &str) -> u32 {
    ssx_formats::attrib::fnv1(id.as_bytes())
}

impl Presentations {
    pub fn clear_records(&mut self) {
        self.map.clear();
    }

    pub fn get(&self, id: &str) -> Option<&Images> {
        self.map.get(&key(id))
    }

    pub fn ask(&mut self, online: &mut dyn Online, id: &str) {
        if self.map.contains_key(&key(id)) {
            return;
        }
        if self.reqs.len() >= MAX_PRESENTATIONS {
            self.notes.push(format!("liveevents: presentation {id:?} not asked: {MAX_PRESENTATIONS} in flight"));
            return;
        }
        let request = PresentationRequest { id: id.to_string() };
        match online::send::<GetPresentationInformation>(online, &request) {
            Ok(p) => self.reqs.push((p, request)),
            Err(e) => self.notes.push(format!("liveevents: presentation {id:?} not asked: {e}")),
        }
    }

    pub fn poll<'a>(&mut self, online: &mut dyn Online, named: impl Iterator<Item = &'a str> + Clone) -> bool {
        let mut changed = false;
        let mut i = 0;
        while i < self.reqs.len() {
            let Status::Ready(end) = self.reqs[i].0.poll(online) else {
                i += 1;
                continue;
            };
            let (_, asked) = self.reqs.remove(i);
            changed |= self.answer(end, &asked, named.clone());
        }
        changed
    }

    fn answer<'a>(
        &mut self,
        end: Result<Presentation, OnlineError>,
        asked: &PresentationRequest,
        named: impl Iterator<Item = &'a str>,
    ) -> bool {
        let answer = match end.map_err(|e| e.to_string()).and_then(|a| match a.answers(asked) {
            Ok(()) => Ok(a),
            Err(e) => Err(e.to_string()),
        }) {
            Ok(a) => a,
            Err(e) => {
                self.notes.push(format!("liveevents: presentation {:?} not answered: {e}", asked.id));
                return false;
            }
        };
        let k = key(&answer.id);
        if !self.map.contains_key(&k) && self.map.len() >= MAX_PRESENTATIONS {
            let keep: BTreeSet<u32> = named.map(key).chain([key(DEFAULT)]).collect();
            self.map.retain(|k, _| keep.contains(k));
            if self.map.len() >= MAX_PRESENTATIONS {
                self.notes
                    .push(format!("liveevents: presentation {:?} not kept: {MAX_PRESENTATIONS} mapped", answer.id));
                return false;
            }
        }
        self.map.entry(k).or_insert(Images { icon: answer.icon, billboard: answer.billboard });
        true
    }
}

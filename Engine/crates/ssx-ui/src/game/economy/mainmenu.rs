use super::content::ContentManager;
use super::dime::NEVER_SHOW;
use crate::game::loc::Localization;

pub const OFFERS: &str = "mainmenuoffers";
pub const UPDATES: &str = "updates";
pub const REDOWNLOAD: &str = "TXT_STORE_REDOWNLOAD_MAINMENU";
pub const UPDATE: &str = "TXT_STORE_UPDATE_MAINMENU";

pub const IMAGE_BASE: &str = "";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    pub id: u32,
    pub text: String,
    pub image: Vec<u8>,
}

pub fn summaries(cm: &ContentManager, loc: &mut Localization) -> Vec<Summary> {
    let mut out = Vec::new();
    let Some(offers) = cm.category(OFFERS) else { return out };
    let mut taken: Vec<u32> = Vec::new();
    for r in offers.records.iter().filter_map(|&id| cm.record(id)) {
        if r.current() || r.meta.as_bytes().starts_with(NEVER_SHOW.as_bytes()) {
            continue;
        }
        let at = taken.partition_point(|&t| (t as i32) < (r.id as i32));
        if taken.get(at) == Some(&r.id) {
            continue;
        }
        taken.insert(at, r.id);
        out.push(Summary { id: r.id, text: r.description.clone(), image: r.image.clone() });
    }
    let Some(updates) = cm.category(UPDATES) else { return out };
    for r in updates.records.iter().filter_map(|&id| cm.record(id)) {
        let label = if r.state & 0x10 != 0 {
            REDOWNLOAD
        } else if r.state & 0x04 != 0 {
            UPDATE
        } else {
            continue;
        };
        let at = taken.partition_point(|&t| (t as i32) < (r.id as i32));
        if taken.get(at) == Some(&r.id) {
            continue;
        }
        let text = loc.format(label, &[&r.name]);
        out.push(Summary { id: r.id, text, image: r.image.clone() });
    }
    out
}

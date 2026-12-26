mod engine;
mod events;
mod feed;
mod fill;
#[cfg(test)]
mod online_tests;
#[cfg(test)]
mod tests;

pub use engine::{Candidate, Collector, DropRow, Extra, Likes, Objects, PeakDrop, Rival, gear_key, kind};
pub use fill::{fill, title_icon};

use ssx_assets::career::DropType;
use ssx_assets::career::profile::DropState;
use ssx_assets::career::random::GlobalRandom;

use super::{FeEnv, FrontEnd};
use crate::game::activity::wall::List;
use crate::game::challenges::BoardDrop;
use crate::game::friends::screen::friend_ids;
use crate::game::liveevents::drops::fe_lookup;
use crate::game::records::rows::{FriendSource, own_key};
use crate::game::value_names::ui_key;
use crate::game::values::UiValues;

const GLOBE_RECOMMENDATION_BODY: u16 = ui_key("GLOBE_RecommendationBody");
const GLOBE_RECOMMENDATION_DROP_BODY: u16 = ui_key("GLOBE_RecommendationDropBody");
const GLOBE_RECOMMENDATION_ENABLED: u16 = ui_key("GLOBE_RecommendationEnabled");
const GLOBE_RECOMMENDATION_GAMERTAG_ICON: u16 = ui_key("GLOBE_RecommendationGamertagIcon");
const GLOBE_RECOMMENDATION_GAMERTAG_ID: u16 = ui_key("GLOBE_RecommendationGamertagId");
const GLOBE_RECOMMENDATION_GAMERTAG_NAME: u16 = ui_key("GLOBE_RecommendationGamertagName");
const GLOBE_RECOMMENDATION_TITLE: u16 = ui_key("GLOBE_RecommendationTitle");
const GLOBE_RECOMMENDATION_TITLE_ICON: u16 = ui_key("GLOBE_RecommendationTitleIcon");
const RECOMMENDS_IS_RIVAL: u16 = ui_key("RECOMMENDS_isRival");
const RECOMMENDS_RECOMMENDATION_DESCRIPTION: u16 = ui_key("RECOMMENDS_recommendationDescription");
const RECOMMENDS_RECOMMENDATION_TITLE: u16 = ui_key("RECOMMENDS_recommendationTitle");

pub const COUNT: usize = 10;

const USER_GAMERTAG: u16 = ui_key("USER_gamertag");

#[derive(Clone, Debug, Default)]
pub struct Recommend {
    pub likes: Likes,
    pub since: crate::game::challenges::Since,
    pub objects: Objects,
    pub list: Vec<Entry>,
    pub flow_drop: u32,
    pub chosen: Option<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: u32,
    pub title: String,
    pub body: String,
    pub drop_body: String,
    pub title_icon: String,
    pub picture: String,
    pub friend: u64,
    pub gamertag: String,
}

const GEAR_NAMES: [&str; engine::GEAR_TYPES] = [
    "TXT_REQUIREDEQUIPMENT_WINGSUIT",
    "TXT_REQUIREDEQUIPMENT_ICEAXE",
    "TXT_REQUIREDEQUIPMENT_OXYGEN",
    "TXT_REQUIREDEQUIPMENT_THERMALPROTECTION",
    "TXT_REQUIREDEQUIPMENT_ARMOUR",
    "TXT_REQUIREDEQUIPMENT_NIGHTVISION",
    "TXT_REQUIREDEQUIPMENT_WHITEOUTVISION",
];
const GEAR_BODIES: [&str; engine::GEAR_TYPES] = [
    "TXT_RECOMMENDATION_LIKEIT_WINGSUIT_REQUIRED",
    "TXT_RECOMMENDATION_LIKEIT_ICEAXE_REQUIRED",
    "TXT_RECOMMENDATION_LIKEIT_OXYGEN_REQUIRED",
    "TXT_RECOMMENDATION_LIKEIT_THERMALPROTECTION_REQUIRED",
    "TXT_RECOMMENDATION_LIKEIT_ARMOUR_REQUIRED",
    "TXT_RECOMMENDATION_LIKEIT_HEADLAMP_REQUIRED",
    "TXT_RECOMMENDATION_LIKEIT_PULSEGOGGLE_REQUIRED",
];

pub fn explore_peaks(fe: &FrontEnd, values: &UiValues) -> Vec<Vec<PeakDrop>> {
    let Some(nodes) = fe.globe_scene.as_ref().map(|s| &s.nodes) else { return Vec::new() };
    let f = &fe.friends;
    let friends =
        FriendSource { lists: &f.lists, names: &f.names, hidden: &f.hidden, controller: f.controller, own: f.own };
    let mut out = Vec::new();
    for &range in nodes.ranges.keys() {
        for peak in nodes.peaks_of(range) {
            let drops = nodes
                .drops_of(peak.key)
                .filter_map(|d| fe.career.event(d.key))
                .filter(|e| e.drop_type == DropType::Explore)
                .map(|e| PeakDrop {
                    key: e.key,
                    cost: e.cost as u32,
                    event_type: e.event_type,
                    required: e.required.clone(),
                    open: fe.profile.drop_state(e.key) != DropState::Locked,
                    rows: BoardDrop {
                        key: ssx_ridernet_proto::DropKey(e.key),
                        event_type: e.event_type,
                        own: super::globe::own_best(fe, values, e.key),
                    }
                    .rows(&fe.boards, &friends, false),
                })
                .collect();
            out.push(drops);
        }
    }
    out
}

pub fn build(fe: &mut FrontEnd, env: &mut FeEnv, count: usize, mode: i64, filter: u32) {
    clear(fe);
    let all = filter == 0;
    let peaks = if all || mode == 0 { Some(explore_peaks(fe, env.values)) } else { None };
    let users = friend_ids(&fe.friends.lists);
    let own_name = env.values.str(USER_GAMERTAG).to_owned();
    let valid = |key: u32| fe_lookup(&fe.career, &fe.quick_track.made, key).valid();
    let events = &*env.live_events.0;
    let src = feed::Feed {
        items: fe.feed.items(List::Feed),
        users: &users,
        own: env.ridernet.me().map_or(0, |u| u.id.get()),
        own_key: own_key(&own_name),
        now: env.live_events.1,
        events,
        valid: &valid,
    };
    let mut objects = std::mem::take(&mut fe.recommend.objects);
    let mut collector = Collector::default();
    if let Some(peaks) = &peaks {
        let peaks = peaks.iter().map(Vec::as_slice);
        engine::explore(peaks, &src, &fe.recommend.likes, &mut collector, &mut objects, &mut GlobalRandom);
    }
    if all || mode == 3 {
        let keys = fe.drop_db.query_career(&fe.career, 3);
        let bank = fe.profile.credits();
        let lookup = |key: u32| {
            let drop_type = fe.career.event(key).map_or(DropType::None, |e| e.drop_type);
            events.generated_entry(&fe_lookup(&fe.career, &fe.quick_track.made, key), drop_type)
        };
        events::global(&src, &keys, bank, &lookup, &mut collector, &mut objects);
    }
    let picks = engine::listed(&collector, &mut objects, count, fe.current_drop, &mut GlobalRandom);
    fe.recommend.objects = objects;
    let list: Vec<Entry> = picks.iter().map(|c| fill(fe, env.values, env.loc, env.live_events.1, c)).collect();
    let names: Vec<String> = picks.iter().zip(&list).map(|(c, e)| format!("{} ({:#010x})", e.title, c.drop)).collect();
    fe.note(format!(
        "recommendations (0xCEF464A4 {{{count}, {mode}, {filter}}}): {} — {}",
        list.len(),
        names.join(", ")
    ));
    fe.recommend.list = list;
}

fn show(fe: &mut FrontEnd, env: &mut FeEnv, c: &Candidate, e: &Entry) {
    let v = &mut *env.values;
    v.set_str(RECOMMENDS_RECOMMENDATION_TITLE, e.title.clone());
    v.set_str(RECOMMENDS_RECOMMENDATION_DESCRIPTION, e.body.clone());
    v.set_bool(RECOMMENDS_IS_RIVAL, c.kind == kind::RIVAL);
    v.set_bool(GLOBE_RECOMMENDATION_ENABLED, true);
    v.set_str(GLOBE_RECOMMENDATION_TITLE, e.title.clone());
    v.set_str(GLOBE_RECOMMENDATION_BODY, e.body.clone());
    v.set_str(GLOBE_RECOMMENDATION_DROP_BODY, e.drop_body.clone());
    v.set_str(GLOBE_RECOMMENDATION_TITLE_ICON, e.title_icon.clone());
    v.set_str(GLOBE_RECOMMENDATION_GAMERTAG_ICON, e.picture.clone());
    v.set_str(GLOBE_RECOMMENDATION_GAMERTAG_NAME, e.gamertag.clone());
    v.set_long(GLOBE_RECOMMENDATION_GAMERTAG_ID, e.friend as i64);
    fe.recommend.flow_drop = c.drop;
}

pub fn highlight(fe: &mut FrontEnd, env: &mut FeEnv, index: usize) {
    let Some(id) = fe.recommend.list.get(index).map(|e| e.id) else { return };
    let Some(c) = fe.recommend.objects.get(id).cloned() else {
        fe.note(format!("recommendation {index}: message 0x82549A5E {{{id}}} — no candidate under the id"));
        return;
    };
    let entry = fill(fe, env.values, env.loc, env.live_events.1, &c);
    fe.note(format!("recommendation {index}: message 0x82549A5E → {} ({:#010x})", entry.title, c.drop));
    show(fe, env, &c, &entry);
    super::postrace::select_drop(fe, env, c.mode, c.drop);
}

pub fn accept(fe: &mut FrontEnd, env: &mut FeEnv, id: u32) {
    let Some(c) = fe.recommend.objects.get(id).cloned() else {
        fe.note(format!("recommendation taken: message 0xCC4A7421 {{{id}, 1}} — no candidate under the id"));
        return;
    };
    let entry = fill(fe, env.values, env.loc, env.live_events.1, &c);
    let screen = match c.mode {
        0 => Some(super::flow::DropScreen::Explore),
        3 => Some(super::flow::DropScreen::GlobalEvents),
        _ => None,
    };
    if let Some(screen) = screen {
        fe.note(format!("recommendation taken: message 0x8983A20F {{{:#x}, {:#010x}}}", screen.id(), c.drop));
        super::flow::drop_message(fe, env, screen, c.drop);
    }
    fe.note(format!("recommendation taken: message 0x14649424 {{{:#010x}}}", c.drop));
    if let Some(s) = fe.globe_scene.as_mut() {
        s.select_drop(c.drop);
    }
    show(fe, env, &c, &entry);
}

pub fn clear(fe: &mut FrontEnd) {
    for e in &fe.recommend.list {
        fe.recommend.objects.release(e.id);
    }
    fe.recommend.list.clear();
}

pub fn sweep(fe: &mut FrontEnd) {
    fe.recommend.objects.sweep();
}

pub fn track_upvote(fe: &mut FrontEnd, env: &mut super::FeEnv) {
    let drop = fe.current_drop;
    let record = fe.career.event(drop).cloned();
    let handle = crate::game::liveevents::drops::fe_lookup(&fe.career, &fe.quick_track.made, drop);
    let drop_type = record.as_ref().map_or(DropType::None, |e| e.drop_type);
    let key = ssx_ridernet_proto::DropKey(drop);
    if fe.feed.like_it(env.ridernet.online(), &fe.friends, key, &handle, drop_type, env.live_events.0) {
        fe.note(format!("0x82459428: the favourite of {drop:#010x} posted (0x3F9)"));
    }
    let required = record.map(|e| e.required).unwrap_or_default();
    fe.recommend.likes.like(drop, &required);
    fe.note(format!("A_TrackUpvote: message 0x187FBCE5 {{{drop:#010x}}} → likes {:?}", fe.recommend.likes));
}

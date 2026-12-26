use super::glue::Creator;
use crate::game::fe::hint::{HINT_ID, HINT_NO_INPUT};
use crate::game::fe::{FeEnv, FrontEnd, globe, screens};

pub const FEED_HINT: u32 = 0x4F75_2EAD;

pub fn start(fe: &mut FrontEnd, env: &mut FeEnv) {
    fe.signin.start_feed(env.values);
    env.values.set_int(HINT_ID, FEED_HINT as i32);
    env.values.set_bool(HINT_NO_INPUT, true);
    fe.note(format!(
        "the feed's op (0x82460D20): UI 0x214 = {FEED_HINT:#010x}, UI 0x215 = 1, message 0xFCCD4EB8 {{1}}"
    ));
    fe.popup_message(1);
}

pub fn end(fe: &mut FrontEnd, env: &mut FeEnv) {
    while let Some(end) = fe.signin.take_end(Creator::Feed) {
        fe.note(format!("the feed's op ended (0x8245F3E0, result {} not read): message 0x03C0FC45", end.result));
        globe_repost(fe, env);
        env.values.set_bool(HINT_NO_INPUT, false);
    }
}

pub fn globe_repost(fe: &mut FrontEnd, env: &mut FeEnv) {
    let (kind, node) = match fe.screen {
        screens::id::EXPLORE_RANGE => (1, fe.globe.range),
        screens::id::EXPLORE_PEAK => (2, fe.globe.peak),
        screens::id::EXPLORE_DROP => (3, fe.globe.drop),
        _ => return,
    };
    fe.note(format!("message 0x03C0FC45 → 0x82543A68: SelectedGlobeNodeMessage {{{kind}, {node:#010x}}}"));
    globe::write_panels(fe, env);
}

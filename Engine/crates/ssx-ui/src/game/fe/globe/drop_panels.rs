use super::*;

pub fn drop_point(fe: &FrontEnd, drop: u32) -> (f32, f32) {
    let Some(e) = fe.career.event(drop) else { return (0.0, 0.0) };
    if (e.drop_type == DropType::Custom && e.custom_status == 2) || e.drop_type == DropType::Type2 {
        return (0.0, 0.0);
    }
    point_of(&fe.career.drop_positions.entries, e)
}

fn point_of(positions: &[(String, f32, f32)], e: &ssx_assets::career::Event) -> (f32, f32) {
    let name = fnv1(e.name.as_bytes());
    positions
        .iter()
        .find(|(n, _, _)| fnv1(n.as_bytes()) == name)
        .map_or((e.map_point[0], e.map_point[1]), |&(_, x, y)| (x, y))
}

pub fn write_panels(fe: &mut FrontEnd, env: &mut FeEnv) {
    match fe.screen {
        0x43 | 0x44 | 0xD | 0xE => write_peak(fe, env),
        _ => {}
    }
    match fe.screen {
        0x44 => write_campaign_drop(fe, env, fe.globe.drop),
        0xE => {
            let drop = fe.globe.drop;
            write_explore_drop(fe, env, drop);
        }
        _ => {}
    }
    super::recount_friends(fe, &env.geocache.friends_ids());
    if matches!(fe.screen, 0x44 | 0xE | 0x11) {
        super::panel::write(fe, env, fe.globe.drop);
        let (x, y) = drop_point(fe, fe.globe.drop);
        env.values.set_float(DROP_INDICATOR_X, x);
        env.values.set_float(DROP_INDICATOR_Y, y);
    }
    fe.publish.push("dp_drop_metadata".into());
}

pub(super) fn write_peak(fe: &FrontEnd, env: &mut FeEnv) {
    let Some(p) = fe.career.peak(fe.globe.peak) else { return };
    let title = match p.campaign_type {
        1 => "TXT_PEAK_TYPE_EVENT",
        2 => "TXT_PEAK_TYPE_DD",
        3 => "TXT_PEAK_TYPE_BACKCOUNTRY",
        _ => "TXT_PEAK_TYPE_DETAILS",
    };
    let (enabled, t, asset, name, desc) =
        if world_tour(fe) { (0x46, 0x44, 0x41, 0x43, 0x42) } else { (0x8E, 0x8D, 0x8A, 0x8C, 0x8B) };
    let v = &mut *env.values;
    v.set_bool(enabled, true);
    v.set_str(t, title);
    v.set_str(asset, p.image.clone());
    v.set_str(name, p.title.clone());
    v.set_str(desc, p.info.clone());
}

pub(crate) fn drop_reward(fe: &FrontEnd, drop: u32) -> i64 {
    let reward = fe.career.event(drop).map_or(0, |e| e.reward);
    if fe.profile.drop_state(drop) == DropState::Completed {
        reward.min(ssx_assets::career::profile::CAMPAIGN_REPLAY_CAP)
    } else {
        reward
    }
}

pub(super) fn write_campaign_drop(fe: &FrontEnd, env: &mut FeEnv, drop: u32) {
    let Some(e) = fe.career.event(drop) else { return };
    let state = fe.profile.drop_state(drop);
    let loc = &mut *env.loc;
    let v = &mut *env.values;
    v.set_str(0x72, "");
    v.set_bool(0x84, false);
    v.set_str(0x75, "");
    v.set_str(0x76, "");
    v.set_int(0x3C, drop_reward(fe, drop) as i32);
    v.set_bool(0x3B, false);
    let (body, heading, completed, locked) = match state {
        DropState::Locked => (loc.text(&e.unlock_text), loc.text("TXT_LOCKED"), false, true),
        DropState::Unlocked => (loc.text(&e.goal_body), loc.text("TXT_DROP_DETAILS"), false, false),
        DropState::Completed => (loc.text(&e.goal_body), loc.text("TXT_COMPLETED"), true, false),
    };
    v.set_str(0x71, body);
    v.set_str(0x73, heading);
    v.set_bool(0x50, completed);
    v.set_bool(0x51, locked);
    v.set_bool(0x40, false);
    v.set_bool(0x79, true);
    v.set_str(0x37, "assets\\gamertagIcons\\zoe_round.dds");
    let (mut titles, mut images) = (Vec::new(), Vec::new());
    if e.deadly_descent {
        v.set_int(0x3E, 1);
        let (image, title) = DEADLY_DESCENTS
            .iter()
            .find(|(k, _, _)| *k == drop)
            .map_or(("assets/campaign/image_dd_whiteout.dds", None), |(_, i, t)| (*i, Some(*t)));
        images.push(image.to_string());
        titles.push(title.map_or_else(|| "undefined".to_string(), |t| loc.text(t)));
    } else if e.rivals.is_empty() {
        v.set_int(0x3E, 0);
    } else if e.rivals.len() < 4 {
        v.set_int(0x3E, 2);
        for r in &e.rivals {
            let Some(rider) = fe.career.riders.iter().find(|x| x.key == *r) else { continue };
            titles.push(loc.text(&rider.title));
            images.push(format!("assets\\campaign\\rider_{}.dds", rider.name.to_lowercase()));
        }
        if e.rivals.len() == 1 {
            v.set_bool(0x3B, true);
            images.truncate(1);
        }
    }
    v.set(0x39, crate::game::values::UiValue::List(titles));
    v.set(0x3A, crate::game::values::UiValue::List(images));
}

pub(super) fn write_explore_drop(fe: &mut FrontEnd, env: &mut FeEnv, drop: u32) {
    fe.explore_list = crate::game::fe::explore::ExploreList::build(&fe.profile, drop);
    let Some(e) = fe.career.event(drop).cloned() else { return };
    let e = &e;
    let loc = &mut *env.loc;
    let v = &mut *env.values;
    v.set_str(0x71, loc.text(&e.goal_body));
    v.set_str(0x73, loc.text(&e.hud_title));
    v.set_bool(0x79, true);
    v.set_str(0x7C, loc.text("TXT_EXPLORE_DROP_LEADERBOARDHEADING"));
    v.set_str(0x80, loc.text("TXT_EXPLORE_DROP_LEADERBOARD_RIDERLABEL"));
    let score_label = match e.event_type {
        5..=7 => Some("TXT_EXPLORE_DROP_LEADERBOARD_TIME"),
        0..=2 => Some("TXT_EXPLORE_DROP_LEADERBOARD_SCORE"),
        3 | 4 => Some("TXT_EXPLORE_DROP_LEADERBOARD_SURVIVED"),
        _ => None,
    };
    if let Some(key) = score_label {
        v.set_str(0x81, loc.text(key));
    }
    v.set_str(0x7D, loc.text("TXT_LEADERBOARD_NEXT_PAGE"));
    v.set_str(0x7E, loc.text("TXT_LEADERBOARD_PREV_PAGE"));
    let board = fe.career.ghost_board(e);
    if let [gold, silver, bronze, ..] = board[..] {
        v.set_int(0x87, gold.value as i32);
        v.set_int(0x88, gold.value as i32);
        v.set_int(0x92, silver.value as i32);
        v.set_int(0x6E, bronze.value as i32);
    }
    let ascending = matches!(e.event_type, 5..=7);
    let kind = value_kind(e.event_type) as u8;
    let mut medal_rows = Vec::new();
    for (i, g) in board.into_iter().enumerate() {
        let value = g.value;
        let rider = fe.career.riders.iter().find(|r| r.key == g.character);
        medal_rows.push(crate::game::values::LeaderboardRow {
            value: value as i32,
            name: rider.map(|r| crate::game::leaderboard::ghost_name(loc, &r.title)).unwrap_or_default(),
            icon: rider.map(|r| r.round_icon.clone()).unwrap_or_default(),
            score: crate::game::leaderboard::value_text(loc, kind, value as i32, !ascending),
            rank_text: (i + 1).to_string(),
            reward: loc.currency32(0, true),
            medal: 2 - i as i32,
            rank: i as i32 + 1,
            ..Default::default()
        });
    }
    v.set(0x7B, crate::game::values::UiValue::Rows(medal_rows));
    let medal_count = fe.career.ghost_board(e).len();
    let targets = match fe.career.ghost_board(e)[..] {
        [gold, silver, bronze, ..] => [gold.value, silver.value, bronze.value],
        _ => [u32::MAX; 3],
    };
    let board = friend_board(fe, v, drop);
    let gamertag = v.str(0x22B).to_string();
    let w = crate::game::hud::results::RowWriter { loc: &mut *loc, event_type: e.event_type, gamertag: &gamertag };
    let mut board_rows = w.window(&board, medal_count);
    for row in &mut board_rows {
        let reaches = |target: u32| {
            target == u32::MAX
                || (row.value != -1 && if ascending { row.value as u32 <= target } else { target <= row.value as u32 })
        };
        if let Some(m) = (0..3).find(|&k| reaches(targets[k])) {
            row.medal = 2 - m as i32;
        }
    }
    v.set(0x7A, crate::game::values::UiValue::Rows(board_rows));
    super::panel::write_cost(fe, env, drop);
    write_rival_panel(fe, env, drop);
}

pub(super) fn drop_focus(career: &ssx_assets::career::CareerDb, drop: u32) -> Option<(u32, u32, u32)> {
    let e = career.event(drop)?;
    let (peak, range) = career.peak_and_range(e);
    career.peak(peak).map(|_| (range, peak, drop))
}

pub fn drop_node_selected(fe: &mut FrontEnd, env: &mut FeEnv, drop: u32) {
    if let Some(focus) = drop_focus(&fe.career, drop) {
        (fe.globe.range, fe.globe.peak, fe.globe.drop) = focus;
    }
    super::live::node_selected(fe, env, crate::game::liveevents::screen::Selection::Drop(drop));
    match fe.game_mode {
        1 => write_campaign_drop(fe, env, drop),
        0 => {
            write_explore_drop(fe, env, drop);
            env.values.set_bool(0x89, false);
            env.values.set_bool(0x8E, false);
            env.values.set_bool(0x79, true);
        }
        _ => {}
    }
    super::panel::write(fe, env, drop);
    fe.publish.push("dp_drop_metadata".into());
}

pub const RIVAL_PANEL: u16 = 0x90;

pub(super) fn value_kind(event_type: i64) -> u32 {
    match event_type {
        0..=2 => 1,
        5..=7 => 0,
        3 | 4 | 8 => 2,
        _ => 3,
    }
}

pub(crate) fn rival_reward(fe: &FrontEnd, e: &ssx_assets::career::data::Event, value: u32) -> i64 {
    let time = value_kind(e.event_type) == 0;
    let (mut missed, mut target) = (0usize, 0u32);
    for g in fe.career.medal_targets(e).into_iter().take(3) {
        let reached = g == u32::MAX || (value != u32::MAX && if time { value <= g } else { g <= value });
        if reached {
            target = g;
            break;
        }
        missed += 1;
    }
    let Some(tier) = fe.career.explore_rewards.get(e.reward.clamp(0, 4) as usize) else { return 0 };
    let unk = |key: u32| tier.unk.iter().find(|(k, _)| *k == key).map_or(0.0, |(_, v)| *v);
    match missed {
        0 => {
            let (k1, k2) = (unk(0x659D_C832), unk(0xE810_3A31));
            let off = f64::from((value as i32).wrapping_sub(target as i32)).abs();
            let part = ((off / f64::from(target)) as f32 as f64 / k2) as f32;
            let part = if -part < 0.0 { part } else { 0.0 };
            let part = if 1.0 - part < 0.0 { 1.0 } else { part };
            let bonus = part * (tier.gold as f64 * k1) as f32;
            tier.gold + if bonus > 0.0 { i64::from(bonus as i32 / 100) * 100 } else { 0 }
        }
        1 => tier.silver,
        2 => tier.bronze,
        _ => unk(0x7CF2_365E) as i64,
    }
}

pub(crate) fn rival_value(loc: &mut crate::game::loc::Localization, kind: u32, value: u32, flag: bool) -> String {
    if value == u32::MAX {
        return loc.text("TXT_N_A");
    }
    match kind {
        0 if flag => format!("{} {}", loc.race_time(value), loc.text("TXT_RANK_TIME_ABBR")),
        0 => loc.race_time(value),
        1 => loc.abbreviated_int(value),
        2 => crate::game::leaderboard::distance_mm(loc, value, flag),
        _ => String::new(),
    }
}

pub const CHALLENGE_DROP: u16 = 0x10;

pub(crate) fn own_best(
    fe: &FrontEnd,
    values: &crate::game::values::UiValues,
    drop: u32,
) -> Option<crate::game::records::rows::OwnBest> {
    use crate::game::records::rows::{self, OwnBest};
    let gamertag = values.str(0x22B);
    fe.profile.explore_scores.get(&drop).filter(|s| s.score != u32::MAX).map(|s| OwnBest {
        value: s.score,
        modified: s.score_modified,
        key: rows::own_key(gamertag),
        name: crate::game::leaderboard::cut_16(gamertag.to_string()),
        picture: crate::game::gamerpic::local(
            i64::from(values.int(crate::game::fe::pads::USER_CONTROLLER_ID)),
            gamertag,
            crate::game::gamerpic::SMALL,
        ),
        ghost: None,
    })
}

pub(crate) fn friend_board(
    fe: &FrontEnd,
    values: &crate::game::values::UiValues,
    drop: u32,
) -> Vec<crate::game::records::rows::Row> {
    use crate::game::records::rows::{self, FriendSource, Take};
    let Some(e) = fe.career.event(drop) else { return Vec::new() };
    let own = own_best(fe, values, drop);
    let f = &fe.friends;
    let friends =
        FriendSource { lists: &f.lists, names: &f.names, hidden: &f.hidden, controller: f.controller, own: f.own };
    let take = Take { own: true, friends: true, all: false };
    let ascending = value_kind(e.event_type) == 0;
    rows::build(
        Vec::new(),
        &fe.boards,
        ssx_ridernet_proto::DropKey(drop),
        Some(&friends),
        own.as_ref(),
        take,
        ascending,
    )
}

pub fn write_rival_panel(fe: &mut FrontEnd, env: &mut FeEnv, drop: u32) {
    use crate::game::records::rows::{KIND_OWN, rival_pick};
    use crate::game::values::{RivalPanel, UiValue};
    let Some(e) = fe.career.event(drop).cloned() else { return };
    let board = friend_board(fe, env.values, drop);
    let challenged = env.values.int(CHALLENGE_DROP) as u32;
    let friend = env.values.long(crate::game::hud::results::ACTIVITYFEED_CHALLENGE_FRIEND_BLAZE_ID) as u64;
    let pick = rival_pick(&board, ssx_ridernet_proto::DropKey(drop), challenged, friend);
    if pick.clear_friend {
        env.values.set_long(crate::game::hud::results::ACTIVITYFEED_CHALLENGE_FRIEND_BLAZE_ID, 0);
    }
    let Some(row) = pick.row else {
        env.values.set(RIVAL_PANEL, UiValue::Rival(Box::default()));
        return;
    };
    let own = row.kind == KIND_OWN;
    let value = row.value;
    let kind = value_kind(e.event_type);
    let time = kind == 0;
    let reward = rival_reward(fe, &e, value);
    let loc = &mut *env.loc;
    let heading = if time { "TXT_TIME_TO_BEAT_COLON" } else { "TXT_SCORE_TO_BEAT_COLON" };
    let name = if own { env.values.str(0x22B).to_string() } else { row.name.clone() };
    let controller = env.values.int(crate::game::fe::pads::USER_CONTROLLER_ID) as u32;
    let panel = if own {
        RivalPanel {
            title: loc.text("TXT_EXPLORE_RIVAL_TARGETPERSONALBEST"),
            gamertag_icon: crate::game::gamerpic::local(i64::from(controller), &name, crate::game::gamerpic::LARGE),
            score_heading: loc.text(heading),
            score_value: rival_value(loc, kind, value, !time),
            reward_heading: loc.text("TXT_EXPLORE_REWARD_COLON"),
            reward_value: loc.currency32(reward as i32, true),
            rival_name: String::new(),
            target: value,
            reward: reward as i32,
            visible: true,
            personal_best: true,
        }
    } else {
        let mapped = fe.friends.names.get(row.entity).unwrap_or("");
        RivalPanel {
            title: loc.format("TXT_EXPLORE_RIVAL_COLON_NAME", &[&name]),
            gamertag_icon: format!("img://gamerpic://{}_{mapped}_1.dds", fe.friends.controller as u32),
            score_heading: loc.text(heading),
            score_value: rival_value(loc, kind, value, true),
            reward_heading: loc.text("TXT_EXPLORE_RIVAL_BOUNTY_COLON"),
            reward_value: loc.currency32(reward as i32, true),
            rival_name: name.clone(),
            target: value,
            reward: reward as i32,
            visible: true,
            personal_best: false,
        }
    };
    let request_name = if own { loc.text("TXT_PERSONAL_BEST") } else { name };
    fe.explore_list.drop = drop;
    (fe.explore_list.own_best, fe.explore_list.friend) = if own { (Some(value), None) } else { (None, Some(row)) };
    env.values.set_str(0x85, request_name);
    env.values.set_int(0x91, value as i32);
    env.values.set(RIVAL_PANEL, UiValue::Rival(Box::new(panel)));
}

pub fn run_challenge(
    fe: &FrontEnd,
    values: &crate::game::values::UiValues,
    drop: u32,
    value: u32,
) -> Option<crate::game::records::report::Challenge> {
    let row = fe.explore_list.friend(drop)?;
    let e = fe.career.event(drop)?;
    let panel = values.rival(RIVAL_PANEL).filter(|p| p.visible);
    let ascending = value_kind(e.event_type) == 0;
    let beaten = panel.is_some_and(|p| ssx_assets::career::profile::is_better(ascending, value, p.target));
    Some(crate::game::records::report::Challenge { id: row.entity as i64, beaten })
}

#[cfg(test)]
mod tests {
    use super::point_of;

    #[test]
    fn the_score_to_beat_has_two_decimals() {
        use super::rival_value;
        use crate::game::loc::{Language, Localization};
        let mut loc = Localization::empty(Language::English);
        loc.add_port_string("TXT_METER_SHORT_LOWER_CAPS", "%1s m").expect("a free key");
        assert_eq!(rival_value(&mut loc, 2, 328_110, true), "328.11 m");
        assert_eq!(rival_value(&mut loc, 2, 55_468_370, true), "55,468.37 m");
        assert_eq!(rival_value(&mut loc, 2, 100_005, false), "100.00");
        assert_eq!(rival_value(&mut loc, 1, 123_456, true), "123,456");
        assert_eq!(rival_value(&mut loc, 2, u32::MAX, true), "TXT_N_A");
        assert_eq!(rival_value(&mut loc, 3, 328_110, true), "");
    }
    use ssx_assets::career::data::Drop;
    use ssx_assets::career::{CareerDb, DropType, Event, Peak};
    use ssx_formats::attrib::fnv1;

    fn peak(key: u32, range: u32) -> Peak {
        Peak {
            key,
            name: String::new(),
            range,
            title: String::new(),
            info: String::new(),
            image: String::new(),
            selectable: true,
            campaign_type: 1,
            unk_flag: false,
            unk_floats: [0.0; 3],
        }
    }

    fn event(key: u32, drop: u32, peak_ref: u32) -> Event {
        Event {
            key,
            name: String::new(),
            drop,
            event_type: 0,
            drop_type: DropType::Explore,
            mode: String::new(),
            slot: String::new(),
            peak_short: String::new(),
            hud_title: String::new(),
            hud_body: String::new(),
            goal_body: String::new(),
            results_title: String::new(),
            results_body: String::new(),
            unlock_text: String::new(),
            deadly_descent: false,
            warning: 0,
            time_of_day: 0,
            cost: 0,
            difficulty: 0,
            reward: 0,
            places: None,
            targets: Vec::new(),
            required: Vec::new(),
            unk_b683b553: Vec::new(),
            rivals: Vec::new(),
            forced: Vec::new(),
            ghost_drop: false,
            unk_89d02fa4: false,
            unk_12bccfb5: 0,
            unk_0b03fc19: None,
            unk_98e9ebcc: Vec::new(),
            custom_status: 0,
            unk_links: [0; 3],
            peak_ref,
            helicopter: 0,
            map_point: [0.0; 2],
            point: [0.0; 3],
        }
    }

    #[test]
    fn a_drop_missing_from_droppos_takes_its_records_point() {
        let positions = vec![("exp_japan1101_1_1_drop_survive".to_string(), 840.75, 237.5)];
        let mut e = named(event(fnv1(b"exp_dlc_mnt_eddie_drop_2_trick"), 0, 0), "exp_dlc_mnt_eddie_drop_2_trick");
        e.map_point = [864.0, 292.0];
        assert_eq!(point_of(&positions, &e), (864.0, 292.0));
        let mut listed = named(event(fnv1(b"exp_japan1101_1_1_drop_survive"), 0, 0), "exp_japan1101_1_1_drop_survive");
        listed.map_point = [840.0, 237.0];
        assert_eq!(point_of(&positions, &listed), (840.75, 237.5));
        assert_eq!(point_of(&positions, &named(event(1, 0, 0), "00000001")), (0.0, 0.0));
    }

    fn named(e: Event, name: &str) -> Event {
        Event { name: name.to_string(), ..e }
    }

    #[test]
    fn a_generated_drop_takes_its_template_s_point_by_name() {
        let positions = vec![
            ("exp_rockies_whitehorn_drop_1_race".to_string(), 805.792_8, 384.932_4),
            ("exp_rockies_whitehorn_drop_2_trick".to_string(), 813.039_4, 375.165_9),
        ];
        let race = named(event(0xBCDB_AD13, 0, 0), "exp_rockies_whitehorn_drop_1_race");
        let trick = named(event(0x1234_5678, 0, 0), "exp_rockies_whitehorn_drop_2_trick");
        assert_eq!(point_of(&positions, &race), (805.792_8, 384.932_4));
        assert_eq!(point_of(&positions, &trick), (813.039_4, 375.165_9));
        let renamed = named(event(fnv1(b"exp_rockies_whitehorn_drop_1_race"), 0, 0), "elsewhere");
        assert_eq!(point_of(&positions, &renamed), (0.0, 0.0));
    }

    #[test]
    fn a_drop_selected_outside_the_globe_takes_the_globe_focus_of_its_peak() {
        let (range, ge_drop) = (0x5000, 0x6000);
        let peak_key = fnv1(b"whitehorn");
        let drop = Drop {
            key: ge_drop,
            track: "rockies0101".into(),
            track_key: 0,
            peak: "whitehorn".into(),
            title: String::new(),
            selectable: true,
            difficulty: 0,
        };
        let db = CareerDb {
            peaks: vec![peak(peak_key, range), peak(0x7000, 0x5001)],
            drops: vec![drop],
            events: vec![event(0x100, ge_drop, 0), event(0x101, ge_drop, 0x7000), event(0x102, ge_drop, 0x7777)],
            ..Default::default()
        };
        assert_eq!(super::drop_focus(&db, 0x100), Some((range, peak_key, 0x100)));
        assert_eq!(super::drop_focus(&db, 0x101), Some((0x5001, 0x7000, 0x101)));
        assert_eq!(super::drop_focus(&db, 0x102), None);
        assert_eq!(super::drop_focus(&db, 0x999), None);
    }
}

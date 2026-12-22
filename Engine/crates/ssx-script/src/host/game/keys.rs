pub const BINDABLE: &[&str] = &[
    "f2", "f3", "f4", "f5", "f6", "f7", "f8", "f10", "f11", "f12", "0", "1", "2", "3", "4", "5", "6", "7", "8", "9",
    "num_0", "num_1", "num_3", "num_7", "num_9", "num_add", "num_sub", "num_mul", "num_div", "num_dec", "b", "m", "o",
    "p", "u", ",", ".", "/", ";", "'", "[", "]", "-", "=", "`", "\\", "insert", "pause", "scroll",
];

pub const READ_BY_THE_GAME: &[(&str, &str)] = &[
    ("num_8", "Numpad 8 as the right stick (up)"),
    ("num_4", "Numpad 4 as the right stick (left)"),
    ("num_6", "Numpad 6 as the right stick (right)"),
    ("num_2", "Numpad 2 as the right stick (down)"),
    ("num_5", "Numpad 5 as the right stick's click"),
];

pub fn read_by_the_game(name: &str) -> Option<String> {
    READ_BY_THE_GAME
        .iter()
        .find(|(k, _)| *k == name)
        .map(|(k, what)| format!("{k:?} is not a key scripts may bind: the game reads {what} in a ride"))
}

pub const STATES: &[&str] = &["down", "up", "both"];

pub fn bindable(name: &str) -> Option<&'static str> {
    BINDABLE.iter().copied().find(|k| *k == name)
}

pub const LEVEL2_KEYS: &[&str] = &[
    "del", "up", "down", "left", "right", "enter", "bksp", "dp_up", "dp_down", "dp_left", "dp_right", "pad_a", "pad_b",
    "pad_x", "pad_y", "pad_lb", "pad_rb", "pad_view", "pad_menu", "pad_ls", "pad_rs", "a", "c", "d", "e", "f", "g",
    "h", "i", "j", "k", "l", "n", "q", "r", "s", "t", "v", "w", "x", "y", "z", "space", "mouse1", "mouse2", "mouse3",
    "wheel_up", "wheel_dn", "f1",
];

const fn joined<const N: usize>(a: &[&'static str], b: &[&'static str]) -> [&'static str; N] {
    let mut out = [""; N];
    let mut i = 0;
    while i < a.len() {
        out[i] = a[i];
        i += 1;
    }
    let mut j = 0;
    while j < b.len() {
        out[i + j] = b[j];
        j += 1;
    }
    out
}

pub const BINDABLE_2: &[&str] = &joined::<{ BINDABLE.len() + LEVEL2_KEYS.len() }>(BINDABLE, LEVEL2_KEYS);

pub fn keys_at(api: u32) -> &'static [&'static str] {
    if api >= 2 { BINDABLE_2 } else { BINDABLE }
}

pub fn bindable_at(name: &str, api: u32) -> Option<&'static str> {
    keys_at(api).iter().copied().find(|k| *k == name)
}

pub fn level_of(name: &str) -> Option<u32> {
    if bindable(name).is_some() { Some(1) } else { LEVEL2_KEYS.contains(&name).then_some(2) }
}

const RIDE_READS: &[&str] = &[
    "up", "down", "left", "right", "enter", "bksp", "space", "w", "a", "s", "d", "c", "e", "q", "z", "x", "y", "v",
    "i", "j", "k", "l", "t", "h", "dp_up", "dp_down", "dp_left", "dp_right", "pad_a", "pad_b", "pad_x", "pad_y",
    "pad_lb", "pad_rb", "pad_view", "pad_menu", "pad_ls", "pad_rs",
];

pub fn ride_reads(name: &str) -> bool {
    RIDE_READS.contains(&name)
}

pub const MENU_INPUTS: &[&str] = &[
    "enter", "space", "bksp", "x", "y", "up", "down", "left", "right", "q", "e", "z", "c", "v", "w", "a", "s", "d",
    "f", "dp_up", "dp_down", "dp_left", "dp_right", "pad_a", "pad_b", "pad_x", "pad_y", "pad_lb", "pad_rb", "pad_view",
    "pad_ls", "pad_rs", "mouse1", "mouse2", "mouse3", "wheel_up", "wheel_dn",
];

pub const WAY_OUT: &str = "pad_menu";

pub fn engages(name: &str) -> bool {
    bindable_at(name, 2).is_some() && !MENU_INPUTS.contains(&name) && name != WAY_OUT
}

// PORT(choice): a stick's click opens a package's menu as a key of its own does, on its press or its release (a package
// that tells one click from both at once has to wait for the release), since a pad has no button the menus leave free.
// It stays one of `MENU_INPUTS`: the game's menus still get it. The console has no packages.
pub const STICK_CLICKS: &[&str] = &["pad_ls", "pad_rs"];

pub fn answers(name: &str, down: bool) -> bool {
    STICK_CLICKS.contains(&name) || (down && engages(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_unique_and_short_names() {
        let mut seen = std::collections::BTreeSet::new();
        for k in BINDABLE {
            assert!(seen.insert(*k), "{k} twice");
            assert!(!k.is_empty() && k.len() <= 8 && k.is_ascii(), "{k:?}");
            assert_ne!(*k, "f9", "the monitor's key");
            assert_ne!(*k, "f1", "the movie skip");
        }
    }

    #[test]
    fn level_2_widens_level_1_and_the_menu_inputs_are_its_keys() {
        assert_eq!(&BINDABLE_2[..BINDABLE.len()], BINDABLE);
        assert_eq!(&BINDABLE_2[BINDABLE.len()..], LEVEL2_KEYS);
        assert_eq!((BINDABLE.len(), LEVEL2_KEYS.len(), BINDABLE_2.len()), (49, 49, 98));
        let mut seen = std::collections::BTreeSet::new();
        for k in BINDABLE_2 {
            assert!(seen.insert(*k), "{k} twice");
            assert!(!k.is_empty() && k.len() <= 8 && k.is_ascii(), "{k:?}");
            assert!(!["f9", "esc", "escape"].contains(k), "{k}");
            assert!(read_by_the_game(k).is_none(), "{k}");
        }
        for k in MENU_INPUTS.iter().chain(RIDE_READS) {
            assert_eq!(level_of(k), Some(2), "{k}");
        }
        assert!(!MENU_INPUTS.contains(&WAY_OUT) && !engages(WAY_OUT));
        assert!(STICK_CLICKS.iter().all(|k| MENU_INPUTS.contains(k) && answers(k, true) && answers(k, false)));
        assert!(answers("f5", true) && !answers("f5", false) && !answers("pad_a", true) && !answers(WAY_OUT, true));
        let engaging: Vec<&str> = BINDABLE_2.iter().copied().filter(|k| engages(k)).collect();
        let mut want: Vec<&str> = BINDABLE.to_vec();
        want.extend(["del", "g", "h", "i", "j", "k", "l", "n", "r", "t", "f1"]);
        want.sort_unstable();
        let mut got = engaging.clone();
        got.sort_unstable();
        assert_eq!(got, want);
        assert_eq!((bindable_at("up", 1), bindable_at("up", 2)), (None, Some("up")));
        assert_eq!((level_of("f5"), level_of("mouse1"), level_of("num_8")), (Some(1), Some(2), None));
        assert!(ride_reads("pad_menu") && ride_reads("w") && !ride_reads("mouse1") && !ride_reads("f5"));
    }

    #[test]
    fn the_keys_the_ride_reads_are_refused_with_their_reason() {
        for (k, _) in READ_BY_THE_GAME {
            assert_eq!(bindable(k), None, "{k}");
        }
        assert_eq!(BINDABLE.len(), 49);
        assert_eq!(
            read_by_the_game("num_8").as_deref(),
            Some("\"num_8\" is not a key scripts may bind: the game reads Numpad 8 as the right stick (up) in a ride")
        );
        assert_eq!(read_by_the_game("num_7"), None);
        assert_eq!(read_by_the_game("space"), None);
    }
}

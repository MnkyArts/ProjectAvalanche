pub const BINDABLE: &[&str] = &[
    "f2", "f3", "f4", "f5", "f6", "f7", "f8", "f10", "f11", "f12", "0", "1", "2", "3", "4", "5", "6", "7", "8", "9",
    "num_0", "num_1", "num_3", "num_7", "num_9", "num_add", "num_sub", "num_mul", "num_div", "num_dec", "b", "m", "o",
    "p", "u", ",", ".", "/", ";", "'", "[", "]", "-", "=", "`", "\\", "insert", "pause", "scroll", "del", "up", "down",
    "left", "right", "enter", "bksp", "dp_up", "dp_down", "dp_left", "dp_right", "pad_a", "pad_b", "pad_x", "pad_y",
    "pad_lb", "pad_rb", "pad_view", "pad_menu", "pad_ls", "pad_rs", "a", "c", "d", "e", "f", "g", "h", "i", "j", "k",
    "l", "n", "q", "r", "s", "t", "v", "w", "x", "y", "z", "space", "mouse1", "mouse2", "mouse3", "wheel_up",
    "wheel_dn", "f1",
];

pub const MENU_KEYS: &[&str] = &[
    "up", "down", "left", "right", "enter", "bksp", "dp_up", "dp_down", "dp_left", "dp_right", "pad_a", "pad_b",
    "pad_rs",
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
        }
    }

    #[test]
    fn the_keys_the_ride_reads_are_refused_with_their_reason() {
        for (k, _) in READ_BY_THE_GAME {
            assert_eq!(bindable(k), None, "{k}");
        }
        assert_eq!(BINDABLE.len(), 49 + 48 + 1);
        assert_eq!(
            read_by_the_game("num_8").as_deref(),
            Some("\"num_8\" is not a key scripts may bind: the game reads Numpad 8 as the right stick (up) in a ride")
        );
        assert_eq!(read_by_the_game("num_7"), None);
        assert_eq!(read_by_the_game("space"), None);
    }
}

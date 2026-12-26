use super::loc::Localization;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TrickRecordView {
    pub kind: i32,
    pub trick: u32,
    pub flips_fwd: u32,
    pub flips_bwd: u32,
    pub interaction: i32,
    pub tier: u32,
    pub tweaked: bool,
    pub awesome: bool,
    pub super_awesome: bool,
    pub nose_press: bool,
    pub goofy: bool,
    pub duplicate: bool,
    pub spin_fs: f32,
    pub spin_bs: f32,
    pub distance: f32,
    pub time: f32,
}

pub fn trick_type_name(loc: &mut Localization, trick: u32, awesome: bool, super_awesome: bool, rider: &str) -> String {
    const GRABS: [&str; 12] = [
        "FLYINGSQUIRREL",
        "INDY",
        "MELON",
        "MUTE",
        "NOSE",
        "ROCKET",
        "SEATBELT",
        "STALEFISH",
        "STIFFY",
        "TAIL",
        "TRUCKDRIVER",
        "WHEELMAN",
    ];
    let key = match trick {
        1 => format!("TXT_SSX_TRICK_NAME_SIGNATURE_{}", rider.to_ascii_uppercase()),
        2..=13 => {
            let g = GRABS[(trick - 2) as usize];
            match (super_awesome, awesome) {
                (true, _) => format!("TXT_SSX_TRICK_TYPE_GRAB_{g}_SUPERUBER"),
                (false, true) => format!("TXT_SSX_TRICK_TYPE_GRAB_{g}_UBER"),
                _ => format!("TXT_SSX_TRICK_TYPE_GRAB_{g}"),
            }
        }
        14..=31 => {
            let n = (trick - 14) / 3 + 1;
            match (trick - 14) % 3 {
                0 => format!("TXT_SSX_TRICK_TYPE_GRIND_{n}"),
                1 => format!("TXT_SSX_TRICK_TYPE_GRIND_{n}_UBER"),
                _ => format!("TXT_SSX_TRICK_TYPE_GRIND_{n}_SUPERUBER"),
            }
        }
        _ => match added_trick_key(loc, trick, awesome, super_awesome) {
            Some(key) => key,
            None => return String::new(),
        },
    };
    loc.text(&key)
}

pub fn trick_name(loc: &mut Localization, r: &TrickRecordView, rider: &str, short: bool) -> String {
    let number = |loc: &Localization, v: f32| loc.number(f64::from(v), 0);
    let mut out = String::new();
    let sep = |out: &mut String| {
        if !out.is_empty() {
            out.push(' ');
        }
    };
    match r.kind {
        4 => out.push_str(&loc.text("TXT_SSX_TRICK_INTERACTION_REWIND")),
        3 => match r.interaction {
            1 => out.push_str(&loc.text("TXT_SSX_TRICK_INTERACTION_HELI")),
            2 => out.push_str(&loc.text("TXT_SSX_TRICK_INTERACTION_FLARE")),
            0 => out.push_str(&loc.text("TXT_SSX_TRICK_INTERACTION_BONK")),
            i if (0..4).contains(&i) => {
                let t = loc.text("TXT_SSX_TRICK_INTERACTION_UPHILL");
                out.push_str(&format!("{t} ({})", number(loc, r.time)));
            }
            _ => {}
        },
        0 => {
            if r.spin_fs > 0.0 {
                out.push_str(&loc.text("TXT_SSX_TRICK_SPIN_FS"));
                out.push(' ');
                out.push_str(&number(loc, r.spin_fs));
            }
            if r.spin_bs > 0.0 {
                sep(&mut out);
                out.push_str(&loc.text("TXT_SSX_TRICK_SPIN_BS"));
                out.push(' ');
                out.push_str(&number(loc, r.spin_bs));
            }
            if r.trick != 0 {
                let name = trick_type_name(loc, r.trick, r.awesome, r.super_awesome, rider);
                sep(&mut out);
                if r.goofy && r.trick != 1 {
                    out.push_str(&loc.text("TXT_SSX_TRICK_SWITCH"));
                    out.push(' ');
                }
                out.push_str(&name);
                if !short && r.tweaked && r.trick != 1 {
                    out.push(' ');
                    out.push_str(&loc.text("TXT_SSX_TRICK_TWEAK"));
                }
            }
            let mut before = r.spin_fs > 0.0 || r.spin_bs > 0.0 || r.trick != 0;
            for (n, key) in [(r.flips_fwd, "TXT_SSX_TRICK_FLIP_FWD"), (r.flips_bwd, "TXT_SSX_TRICK_FLIP_BWD")] {
                let n = n.cast_signed();
                if n > 0 {
                    if std::mem::replace(&mut before, true) {
                        out.push(' ');
                    }
                    let flip = loc.text(if short { "TXT_SSX_TRICK_FLIP" } else { key });
                    if n == 1 {
                        out.push_str(&flip);
                    } else {
                        out.push_str(&format!("{flip} x{}", loc.int32(n)));
                    }
                }
            }
        }
        1 => {
            out.push_str(&loc.distance_with_unit(r.distance, 0));
            out.push(' ');
            if r.spin_fs > 0.0 {
                out.push_str(&loc.text("TXT_SSX_TRICK_SPIN_FS"));
                out.push(' ');
                out.push_str(&number(loc, r.spin_fs));
                out.push(' ');
            }
            if r.spin_bs > 0.0 {
                out.push_str(&loc.text("TXT_SSX_TRICK_SPIN_BS"));
                out.push(' ');
                out.push_str(&number(loc, r.spin_bs));
                out.push(' ');
            }
            if r.trick != 0 {
                out.push_str(&trick_type_name(loc, r.trick, r.awesome, r.super_awesome, rider));
                out.push(' ');
            }
            out.push_str(&loc.text(if r.tweaked { "TXT_SSX_TRICK_BOARDSLIDE" } else { "TXT_SSX_TRICK_GRIND" }));
        }
        2 => {
            out.push_str(&loc.distance_with_unit(r.distance, 0));
            out.push(' ');
            out.push_str(&loc.text(if r.nose_press { "TXT_SSX_TRICK_NOSEPRESS" } else { "TXT_SSX_TRICK_TAILPRESS" }));
        }
        _ => {}
    }
    out
}

fn added_trick_key(loc: &Localization, trick: u32, awesome: bool, super_awesome: bool) -> Option<String> {
    let routes = loc.content.as_ref()?.trick_routes();
    let t = routes.by_value(trick)?;
    let level = usize::from(awesome || super_awesome) + usize::from(super_awesome);
    t.trick.names.get(level).map(ToString::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::loc::Language;

    #[test]
    fn a_press_and_a_grind_name_their_whole_metres() {
        let mut loc = Localization::empty(Language::English);
        for (k, t) in [
            ("TXT_METER_SHORT_LOWER_CAPS", "%1s m"),
            ("TXT_SSX_TRICK_TAILPRESS", "Tail Press"),
            ("TXT_SSX_TRICK_GRIND", "Grind"),
        ] {
            loc.add_port_string(k, t).expect("a free key");
        }
        let press = TrickRecordView { kind: 2, distance: 12.5, ..Default::default() };
        assert_eq!(trick_name(&mut loc, &press, "", false), "13 m Tail Press");
        let grind = TrickRecordView { kind: 1, distance: 1_234.4, ..Default::default() };
        assert_eq!(trick_name(&mut loc, &grind, "", false), "1,234 m Grind");
    }

    #[test]
    fn flip_counts_are_signed_words_grouped_by_the_language() {
        for (language, grouped) in [
            (Language::English, "1,234"),
            (Language::French, "1 234"),
            (Language::German, "1.234"),
            (Language::Spanish, "1 234"),
            (Language::Italian, "1.234"),
            (Language::Japanese, "1,234"),
        ] {
            let mut loc = Localization::empty(language);
            loc.add_port_string("TXT_SSX_TRICK_FLIP_FWD", "Front Flip").expect("a free key");
            loc.add_port_string("TXT_SSX_TRICK_FLIP_BWD", "Back Flip").expect("a free key");
            let flips = TrickRecordView { flips_fwd: 1_234, flips_bwd: 1, ..Default::default() };
            assert_eq!(trick_name(&mut loc, &flips, "", false), format!("Front Flip x{grouped} Back Flip"));
        }
        let mut loc = Localization::empty(Language::English);
        loc.add_port_string("TXT_SSX_TRICK_FLIP", "Flip").expect("a free key");
        let r = TrickRecordView { flips_fwd: 0x8000_0000, flips_bwd: u32::MAX, ..Default::default() };
        assert_eq!(trick_name(&mut loc, &r, "", true), "");
        let r = TrickRecordView { flips_bwd: i32::MAX.cast_unsigned(), ..Default::default() };
        assert_eq!(trick_name(&mut loc, &r, "", true), "Flip x2.1 TXT_CURRENCY_BILLIONS");
        let r = TrickRecordView { trick: 0xFFFF, flips_fwd: 2, flips_bwd: 3, ..Default::default() };
        assert_eq!(trick_name(&mut loc, &r, "", true), " Flip x2 Flip x3");
    }
}

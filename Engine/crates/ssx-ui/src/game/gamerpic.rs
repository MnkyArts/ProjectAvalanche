pub const USER_IMAGEURL: u16 = 0x22C;

pub const SMALL: u32 = 0;
pub const LARGE: u32 = 1;

pub fn local(controller: i64, gamertag: &str, size: u32) -> String {
    format!("img://gamerpic://{}_{gamertag}_{size}@local.dds", controller as u32)
}

pub fn plain(controller: i64, name: &str, size: u32) -> String {
    format!("img://gamerpic://{}_{name}_{size}.dds", controller as u32)
}

#[cfg(test)]
mod tests {
    use ssx_assets::career::CareerDb;

    use super::*;
    use crate::game::fe::{FeEnv, FrontEnd};
    use crate::game::liveevents::cache::EventCache;
    use crate::game::loc::{Language, Localization};
    use crate::game::values::UiValues;

    #[test]
    fn the_two_forms_print_as_the_format_strings() {
        assert_eq!(local(0, "Player", LARGE), "img://gamerpic://0_Player_1@local.dds");
        assert_eq!(local(3, "a_b c", SMALL), "img://gamerpic://3_a_b c_0@local.dds");
        assert_eq!(plain(2, "anna", SMALL), "img://gamerpic://2_anna_0.dds");
        assert_eq!(plain(-1, "", LARGE), "img://gamerpic://4294967295__1.dds", "%u of the word 0xFFFFFFFF");
    }

    fn with_env<R>(values: &mut UiValues, f: impl FnOnce(&mut FeEnv) -> R) -> R {
        let mut loc = Localization::empty(Language::English);
        let mut nav = Vec::new();
        let mut ridernet = crate::game::ridernet::NoRiderNet::default();
        let mut cache = EventCache::default();
        let mut env = FeEnv {
            values,
            loc: &mut loc,
            nav_events: &mut nav,
            nav_idle: true,
            ridernet: &mut ridernet,
            live_events: (&mut cache, 0),
            geocache: &crate::game::geocache::GeoCache::new(0),
        };
        f(&mut env)
    }

    #[test]
    fn the_sign_in_writes_the_local_picture_of_the_controller() {
        let mut fe = FrontEnd::without_data(CareerDb::default());
        let mut values = UiValues::new();
        for device in [0, 2] {
            values.set_int(crate::game::fe::pads::USER_CONTROLLER_ID, device);
            with_env(&mut values, |env| crate::game::fe::flow::signed_in(&mut fe, env, device));
            let tag = values.str(0x22B).to_string();
            assert!(!tag.is_empty(), "the sign-in names the player");
            let want = format!("img://gamerpic://{device}_{tag}_1@local.dds");
            assert_eq!(values.str(USER_IMAGEURL), want);
            assert_eq!(crate::library::gamer_picture_side(values.str(USER_IMAGEURL)), Some(64), "the 64 x 64 texture");
        }
    }
}

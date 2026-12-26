use mlua::Lua;
use ssx_content::user::FileKind;
use ssx_content::{ContentId, Kind};

use super::{ApiError, Args, Ctx, Need, Param, Ret, Sides, Spec, Ty};
use crate::host::game::state::{MAX_PROFILE_ITEMS, MAX_PROFILE_RIDERS, MusicOrder, OrderClass, STATES, SongId};
use crate::host::game::{record, text};
use crate::value::NetValue;

const fn spec(name: &'static str, params: &'static [Param], returns: &'static [Ty], call: super::Imp) -> Spec {
    Spec { name, sides: Sides::Client, api: 2, params, rest: None, returns, needs: Need::None, call }
}

const fn p(name: &'static str, ty: Ty) -> Param {
    Param { name, ty }
}

// PORT(choice): a package may play its song up to 1.5 times (+3.5 dB) as loud as the disc's own songs sound; 1, the
// default, is their loudness (`ssx_assets` `sfx_bus::SCRIPT_GAIN_DB`). In the menus such a song's level is about -34 dB
// after the music's compressor, so the gain has the room. The console has no scripts' songs; its own Music setting goes
// to the disc's loudness and no further.
pub const MAX_SONG_VOLUME: f64 = 1.5;

const B: &[Ty] = &[Ty::Bool];
const SECONDS: Ty = Ty::Number { min: 0.0, max: 1.0e5 };
const FADE: Ty = Ty::Number { min: 0.0, max: 60.0 };
const PIXELS: Ty = Ty::Int { min: 0, max: 1 << 20 };
const STAGE: Ty = Ty::Number { min: -1.0e7, max: 1.0e7 };

pub const RECORDS: &[(&str, &[(&str, Ty)])] = &[
    (
        "GameState",
        &[
            ("state", Ty::Enum(STATES)),
            ("view", Ty::Opt(&Ty::Str { max: 64 })),
            ("session", Ty::Bool),
            ("event", Ty::Opt(&Ty::Str { max: 32 })),
        ],
    ),
    (
        "Screen",
        &[
            ("width", PIXELS),
            ("height", PIXELS),
            ("stageX", STAGE),
            ("stageY", STAGE),
            ("stageWidth", STAGE),
            ("stageHeight", STAGE),
        ],
    ),
    ("Point", &[("x", STAGE), ("y", STAGE)]),
    (
        "RiderProfile",
        &[
            ("id", Ty::Str { max: 256 }),
            ("name", Ty::Str { max: 128 }),
            ("xp", Ty::Number { min: -1.0e15, max: 1.0e15 }),
            ("level", Ty::Int { min: 0, max: 1000 }),
        ],
    ),
    (
        "Profile",
        &[
            ("credits", Ty::Number { min: -1.0e15, max: i64::MAX as f64 }),
            ("riders", Ty::List(&Ty::Record("RiderProfile"))),
            ("items", Ty::List(&Ty::Str { max: 256 })),
        ],
    ),
    ("MusicOptions", &[("from", Ty::Opt(&SECONDS)), ("fade", Ty::Opt(&FADE))]),
    (
        "MusicState",
        &[
            ("id", Ty::Str { max: 256 }),
            ("position", SECONDS),
            ("length", SECONDS),
            ("playing", Ty::Bool),
            ("volume", Ty::Number { min: 0.0, max: MAX_SONG_VOLUME }),
            ("held", Ty::Bool),
        ],
    ),
];

pub static SPECS: &[Spec] = &[
    spec("game.getState", &[], &[Ty::Record("GameState")], get_state),
    spec("getScreen", &[], &[Ty::Opt(&Ty::Record("Screen"))], get_screen),
    spec("getCursor", &[], &[Ty::Opt(&Ty::Record("Point"))], get_cursor),
    spec("career.getProfile", &[], &[Ty::Opt(&Ty::Record("Profile"))], get_profile),
    spec(
        "music.play",
        &[p("id", Ty::Str { max: ssx_content::id::MAX_ID_LEN }), p("options", Ty::Opt(&Ty::Record("MusicOptions")))],
        B,
        music_play,
    ),
    spec("music.pause", &[], B, music_pause),
    spec("music.resume", &[], B, music_resume),
    spec("music.stop", &[p("fade", Ty::Opt(&FADE))], B, music_stop),
    spec("music.seek", &[p("seconds", SECONDS)], B, music_seek),
    spec("music.setVolume", &[p("volume", Ty::Number { min: 0.0, max: MAX_SONG_VOLUME })], B, music_volume),
    spec("music.getState", &[], &[Ty::Opt(&Ty::Record("MusicState"))], music_state),
    spec("music.hideGameCard", &[p("on", Ty::Bool)], B, hide_game_card),
    spec("music.setGameMenuMusic", &[p("on", Ty::Bool)], B, set_game_menu_music),
    spec("captureMenuKeys", &[p("on", Ty::Bool)], HELD, capture_menu_keys),
];

const HELD: &[Ty] = &[Ty::Bool, Ty::Opt(&Ty::Str { max: 256 })];

fn num(n: f64) -> Option<NetValue> {
    Some(NetValue::Number(n))
}

fn get_state(ctx: &Ctx, _: &Lua, _: Args) -> Result<Vec<Ret>, ApiError> {
    let host = ctx.host()?;
    let w = host.lock();
    let s = &w.game.frame.shell;
    let v = record(vec![
        ("state", Some(text(s.state))),
        ("view", s.view.as_deref().map(text)),
        ("session", Some(NetValue::Bool(s.session))),
        ("event", s.event.as_deref().map(text)),
    ]);
    Ok(vec![Ret::Value(v)])
}

fn get_screen(ctx: &Ctx, _: &Lua, _: Args) -> Result<Vec<Ret>, ApiError> {
    let host = ctx.host()?;
    let w = host.lock();
    let Some(s) = w.game.frame.screen else { return Ok(vec![Ret::Nil]) };
    let f = |x: f32| num(f64::from(x));
    let v = record(vec![
        ("width", num(f64::from(s.width))),
        ("height", num(f64::from(s.height))),
        ("stageX", f(s.stage[0])),
        ("stageY", f(s.stage[1])),
        ("stageWidth", f(s.stage[2])),
        ("stageHeight", f(s.stage[3])),
    ]);
    Ok(vec![Ret::Value(v)])
}

fn get_cursor(ctx: &Ctx, _: &Lua, _: Args) -> Result<Vec<Ret>, ApiError> {
    let host = ctx.host()?;
    let w = host.lock();
    let Some([x, y]) = w.game.frame.cursor else { return Ok(vec![Ret::Nil]) };
    Ok(vec![Ret::Value(record(vec![("x", num(f64::from(x))), ("y", num(f64::from(y)))]))])
}

fn list(items: impl Iterator<Item = NetValue>) -> NetValue {
    NetValue::Table(items.enumerate().map(|(i, v)| (NetValue::Number((i + 1) as f64), v)).collect())
}

fn get_profile(ctx: &Ctx, _: &Lua, _: Args) -> Result<Vec<Ret>, ApiError> {
    let host = ctx.host()?;
    let profile = host.lock().game.frame.profile.clone();
    let Some(pr) = profile else { return Ok(vec![Ret::Nil]) };
    let riders = pr.riders.iter().take(MAX_PROFILE_RIDERS).map(|r| {
        record(vec![
            ("id", Some(text(r.id.as_str()))),
            ("name", Some(text(&crate::env::cap(&r.name, 128)))),
            ("xp", num(r.xp as f64)),
            ("level", num(r.level.clamp(0, 1000) as f64)),
        ])
    });
    let generated = pr.generated.iter().map(|g| text(&g.id.to_string()));
    let items = pr.items.iter().map(|id| text(id.as_str())).chain(generated).take(MAX_PROFILE_ITEMS);
    let v =
        record(vec![("credits", num(pr.credits as f64)), ("riders", Some(list(riders))), ("items", Some(list(items)))]);
    Ok(vec![Ret::Value(v)])
}

fn order(ctx: &Ctx, class: OrderClass, owner: bool, o: MusicOrder) -> Result<Vec<Ret>, ApiError> {
    let host = ctx.host()?;
    let mut w = host.lock();
    if owner && w.game.level2.music_owner.as_deref() != Some(ctx.package.as_str()) {
        return Ok(vec![Ret::Bool(false)]);
    }
    let now = w.now;
    w.game.level2.orders.take(&ctx.package, class, now)?;
    if matches!(o, MusicOrder::Play { .. }) {
        w.game.level2.music_owner = Some(ctx.package.clone());
    }
    if matches!(o, MusicOrder::Stop { .. }) {
        w.game.level2.music_owner = None;
    }
    w.game.orders.music_player.push(o);
    Ok(vec![Ret::Bool(true)])
}

// PORT(choice): a music player's fade is at most 10 s (the game's own music fades take 0.5 s for the music menu's
// preview, 1 s for a level's licensed song, 2.8 s for the front end's at the gameplay start); the console has no
// scripts' music player.
pub(crate) const MAX_FADE: f64 = 10.0;

fn in_range(what: &str, v: f64, lo: f64, hi: f64) -> Result<f64, ApiError> {
    if v.is_finite() && (lo..=hi).contains(&v) {
        Ok(v)
    } else {
        Err(ApiError::Refused(format!("{what} {v}: a number from {lo} to {hi}")))
    }
}

fn max_place() -> f64 {
    ssx_content::audio::Limits::music().max_seconds
}

fn song_named(ctx: &Ctx, text: &str) -> Result<SongId, ApiError> {
    let user = text.split_once(':').is_some_and(|(_, rest)| rest.split('/').next() == Some(ssx_content::user::USER));
    if user {
        return Ok(super::files::listed_user_id(ctx, text, FileKind::Audio)?.into());
    }
    let id = text.parse::<ContentId>().map_err(|e| ApiError::Refused(e.to_string()))?;
    if id.kind() != Kind::Music {
        return Err(format!("{id} is not a music id").into());
    }
    {
        let host = ctx.host()?;
        let w = host.lock();
        let playlist_song = id
            .path()
            .rsplit_once('/')
            .filter(|(_, n)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) && !n.starts_with('0'))
            .and_then(|(parent, _)| ContentId::new(id.namespace(), Kind::Music, parent).ok())
            .is_some_and(|p| w.game.catalog.ids.contains_key(&p));
        if !w.game.catalog.ids.contains_key(&id) && !playlist_song {
            return Err(format!("{id}: no source provides it").into());
        }
    }
    Ok(id.into())
}

fn music_play(ctx: &Ctx, _: &Lua, a: Args) -> Result<Vec<Ret>, ApiError> {
    let id = song_named(ctx, a.str(0).ok_or("no id")?)?;
    let from = match a.field(1, "from") {
        Some(super::Arg::Num(n)) => in_range("from", *n, 0.0, max_place())?,
        _ => 0.0,
    };
    let fade = match a.field(1, "fade") {
        Some(super::Arg::Num(n)) => in_range("fade", *n, 0.0, MAX_FADE)? as f32,
        _ => 0.0,
    };
    order(ctx, OrderClass::Play, false, MusicOrder::Play { package: ctx.package.clone(), id, from, fade })
}

fn music_pause(ctx: &Ctx, _: &Lua, _: Args) -> Result<Vec<Ret>, ApiError> {
    order(ctx, OrderClass::Control, true, MusicOrder::Pause { package: ctx.package.clone() })
}

fn music_resume(ctx: &Ctx, _: &Lua, _: Args) -> Result<Vec<Ret>, ApiError> {
    order(ctx, OrderClass::Control, true, MusicOrder::Resume { package: ctx.package.clone() })
}

fn music_stop(ctx: &Ctx, _: &Lua, a: Args) -> Result<Vec<Ret>, ApiError> {
    let fade = in_range("fade", a.num(0).unwrap_or(0.0), 0.0, MAX_FADE)? as f32;
    order(ctx, OrderClass::Control, true, MusicOrder::Stop { package: ctx.package.clone(), fade })
}

fn music_seek(ctx: &Ctx, _: &Lua, a: Args) -> Result<Vec<Ret>, ApiError> {
    let seconds = in_range("seconds", a.num(0).unwrap_or(0.0), 0.0, max_place())?;
    order(ctx, OrderClass::Seek, true, MusicOrder::Seek { package: ctx.package.clone(), seconds })
}

fn music_volume(ctx: &Ctx, _: &Lua, a: Args) -> Result<Vec<Ret>, ApiError> {
    let volume = in_range("volume", a.num(0).unwrap_or(1.0), 0.0, MAX_SONG_VOLUME)? as f32;
    order(ctx, OrderClass::Control, true, MusicOrder::Volume { package: ctx.package.clone(), volume })
}

fn music_state(ctx: &Ctx, _: &Lua, _: Args) -> Result<Vec<Ret>, ApiError> {
    let host = ctx.host()?;
    let w = host.lock();
    let Some(s) = w.game.frame.song.as_ref().filter(|s| s.package == ctx.package) else { return Ok(vec![Ret::Nil]) };
    let v = record(vec![
        ("id", Some(text(s.id.as_str()))),
        ("position", num(s.position.clamp(0.0, 1.0e5))),
        ("length", num(s.length.clamp(0.0, 1.0e5))),
        ("playing", Some(NetValue::Bool(s.playing))),
        ("volume", num(f64::from(s.volume.clamp(0.0, MAX_SONG_VOLUME as f32)))),
        ("held", Some(NetValue::Bool(s.held))),
    ]);
    Ok(vec![Ret::Value(v)])
}

fn hide_game_card(ctx: &Ctx, _: &Lua, a: Args) -> Result<Vec<Ret>, ApiError> {
    let on = a.bool(0).ok_or("no on")?;
    hold(ctx, on, |l2| &mut l2.song_card)
}

fn set_game_menu_music(ctx: &Ctx, _: &Lua, a: Args) -> Result<Vec<Ret>, ApiError> {
    let on = a.bool(0).ok_or("no on")?;
    hold(ctx, !on, |l2| &mut l2.menu_music_off)
}

fn hold(
    ctx: &Ctx,
    on: bool,
    holders: impl FnOnce(&mut crate::host::game::state::Level2) -> &mut std::collections::BTreeSet<String>,
) -> Result<Vec<Ret>, ApiError> {
    let host = ctx.host()?;
    let mut w = host.lock();
    if w.running(&ctx.package).is_none() {
        return Err("the package is not running".into());
    }
    let holders = holders(&mut w.game.level2);
    if on {
        holders.insert(ctx.package.clone());
    } else {
        holders.remove(&ctx.package);
    }
    Ok(vec![Ret::Bool(true)])
}

// PORT(choice): a package may hold the keys in a ride and on its pause menu too, so its menu opens anywhere — the
// player's own package, whose hold touches the player's ride alone; a server's resource may not (it holds them on the
// menus and the results as before): one press of any key a resource binds (F2, M, a digit) would take a joined player's
// controls in a race until the next Escape, and a resource needs none of it, its binds and actions are heard in a ride
// without a hold. The console had no packages.
fn capture_menu_keys(ctx: &Ctx, _: &Lua, a: Args) -> Result<Vec<Ret>, ApiError> {
    let on = a.bool(0).ok_or("no on")?;
    let host = ctx.host()?;
    let mut w = host.lock();
    if w.running(&ctx.package).is_none() {
        return Err("the package is not running".into());
    }
    let l2 = &mut w.game.level2;
    let refused = |why: &str| Ok(vec![Ret::Bool(false), Ret::Str(why.into())]);
    if !on {
        l2.menu_keys.remove(&ctx.package);
        return Ok(vec![Ret::Bool(false), Ret::Nil]);
    }
    if l2.menu_keys.contains(&ctx.package) {
        return Ok(vec![Ret::Bool(true), Ret::Nil]);
    }
    if !l2.menu_frame.open {
        return refused(
            "the game's screens are not up (the Mods screens, a popup, a tutorial hint, the chat, a text field, the \
             system UI, a movie)",
        );
    }
    if ctx.server && l2.menu_frame.ride {
        return refused("a server's resource does not take the keys in a ride or on its pause menu");
    }
    if !l2.engages(&ctx.package) {
        return refused(
            "only in answer to the player: from the press of a key the game does not read (its bind or onClientKey) \
             or of the package's own action (its onClientAction)",
        );
    }
    l2.menu_keys.insert(ctx.package.clone());
    Ok(vec![Ret::Bool(true), Ret::Nil])
}

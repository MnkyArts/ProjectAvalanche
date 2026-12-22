mod image;

pub(super) use image::METHODS as IMAGE_METHODS;

use mlua::{Lua, Value};
use ssx_content::live::LiveId;
use ssx_content::runtime::{MAX_OVERRIDES, OverrideFrom, fits, is_background, is_movie_slot, user_kind};
use ssx_content::user::{FileKind, UserId, kind_named};
use ssx_content::{ContentId, Kind};

use super::{ApiError, Args, Ctx, NameKind, Need, Param, Ret, Sides, Spec, Ty};
use crate::host::game::files::{MAX_TITLE, PickOrder};
use crate::host::game::{record, text};
use crate::value::{NetValue, ValueLimits};

const fn spec(name: &'static str, params: &'static [Param], returns: &'static [Ty], call: super::Imp) -> Spec {
    Spec { name, sides: Sides::Client, api: 2, params, rest: None, returns, needs: Need::None, call }
}

const fn files(name: &'static str, params: &'static [Param], returns: &'static [Ty], call: super::Imp) -> Spec {
    Spec { needs: Need::Files, ..spec(name, params, returns, call) }
}

const fn p(name: &'static str, ty: Ty) -> Param {
    Param { name, ty }
}

const B: &[Ty] = &[Ty::Bool];
const KINDS: &[&str] = &["image", "audio", "movie"];
const KIND: Ty = Ty::Enum(KINDS);
const ID: Ty = Ty::Str { max: ssx_content::id::MAX_ID_LEN };
const TAG: Ty = Ty::Str { max: ssx_content::user::tags::MAX_TEXT };

pub const RECORDS: &[(&str, &[(&str, Ty)])] = &[
    (
        "UserFile",
        &[
            ("id", ID),
            ("name", Ty::Str { max: 64 }),
            ("bytes", Ty::Number { min: 0.0, max: 1.0e12 }),
            ("title", Ty::Opt(&TAG)),
            ("artist", Ty::Opt(&TAG)),
        ],
    ),
    ("PickOptions", &[("kind", KIND), ("also", Ty::Opt(&KIND)), ("title", Ty::Opt(&Ty::Str { max: MAX_TITLE }))]),
];

pub static SPECS: &[Spec] = &[
    files("files.openFolder", &[p("kind", Ty::Opt(&KIND))], B, open_folder),
    files("files.list", &[p("kind", KIND)], &[Ty::List(&Ty::Record("UserFile"))], list),
    files("files.remove", &[p("id", ID)], B, remove),
    files("files.rename", &[p("id", ID), p("name", Ty::Str { max: 64 })], &[ID], rename),
    files("files.pick", &[p("options", Ty::Record("PickOptions")), p("done", Ty::Function)], B, pick),
    spec("content.override", &[p("id", Ty::Name(NameKind::ContentId)), p("source", ID)], B, override_id),
    spec("content.clearOverride", &[p("id", Ty::Name(NameKind::ContentId))], B, clear_override),
    spec("content.setMoviePaused", &[p("id", Ty::Name(NameKind::ContentId)), p("paused", Ty::Bool)], B, set_paused),
    spec("content.setGraded", &[p("id", Ty::Name(NameKind::ContentId)), p("graded", Ty::Bool)], B, set_graded),
    spec("storage.getProfile", &[p("key", Ty::Name(NameKind::StorageKey))], &[Ty::Value], get_profile),
    spec("storage.setProfile", &[p("key", Ty::Name(NameKind::StorageKey)), p("value", Ty::Value)], &[], set_profile),
    spec("image.new", &[p("width", image::SIDE), p("height", image::SIDE)], &[Ty::Handle("Image")], image::new),
];

fn declared(ctx: &Ctx, name: &str) -> Result<FileKind, ApiError> {
    let kind = kind_named(name).ok_or_else(|| format!("{name}: not a kind of file"))?;
    if !ctx.grants.files.contains(&kind) {
        return Err(format!("the package does not declare [permissions] files \"{name}\"").into());
    }
    Ok(kind)
}

fn own_user_id(ctx: &Ctx, id: &str) -> Result<UserId, ApiError> {
    let id = UserId::parse(id).ok_or_else(|| format!("{id}: not a user file's id (<package>:user/<kind>/<name>)"))?;
    if id.package() != ctx.package {
        return Err(format!("{id}: another package's file").into());
    }
    declared(ctx, id.kind().name())?;
    Ok(id)
}

fn open_folder(ctx: &Ctx, _: &Lua, a: Args) -> Result<Vec<Ret>, ApiError> {
    let kind = a.str(0).map(|k| declared(ctx, k)).transpose()?;
    let host = ctx.host()?;
    let mut w = host.lock();
    let now = w.now;
    if !w.game.files.open_allowed(&ctx.package, now) {
        return Ok(vec![Ret::Bool(false)]);
    }
    w.game.orders.files.open_folder.push((ctx.package.clone(), kind));
    Ok(vec![Ret::Bool(true)])
}

fn list(ctx: &Ctx, _: &Lua, a: Args) -> Result<Vec<Ret>, ApiError> {
    let kind = declared(ctx, a.str(0).ok_or("no kind")?)?;
    let host = ctx.host()?;
    let mut w = host.lock();
    let now = w.now;
    let files = w.game.files.listing(&ctx.package, kind, now, false)?.files.clone();
    note_tags(ctx, &mut w);
    let mut out = Vec::with_capacity(files.len());
    for f in &files {
        let id = UserId::new(&ctx.package, kind, &f.name)?;
        let song = (kind == FileKind::Audio).then(|| w.game.files.song(&ctx.package, &f.file));
        out.push(record(vec![
            ("id", Some(text(&id.to_string()))),
            ("name", Some(text(&f.name))),
            ("bytes", Some(NetValue::Number(f.size as f64))),
            ("title", song.map(|t| text(t.and_then(|t| t.title()).or(f.title.as_deref()).unwrap_or(&f.name)))),
            ("artist", song.flatten().and_then(|t| t.artist()).map(text)),
        ]));
    }
    let list =
        NetValue::Table(out.into_iter().enumerate().map(|(i, v)| (NetValue::Number((i + 1) as f64), v)).collect());
    Ok(vec![Ret::Value(list)])
}

fn note_tags(ctx: &Ctx, w: &mut crate::host::world::World) {
    let notes = w.game.files.take_tag_notes(&ctx.package);
    if let Some(p) = w.packages.get(&ctx.package) {
        for n in notes {
            p.vm.note(n);
        }
    }
}

pub(super) fn listed_user_id(ctx: &Ctx, id: &str, kind: FileKind) -> Result<UserId, ApiError> {
    let id = UserId::parse(id).ok_or_else(|| format!("{id}: not a user file's id (<package>:user/<kind>/<name>)"))?;
    if id.package() != ctx.package {
        return Err(format!("{id}: another package's file").into());
    }
    if id.kind() != kind {
        return Err(format!("{id}: not a file of the kind {}", kind.name()).into());
    }
    declared(ctx, kind.name())?;
    let host = ctx.host()?;
    let mut w = host.lock();
    let now = w.now;
    let listed = w.game.files.listing(&ctx.package, kind, now, false)?.find(id.name()).is_some();
    note_tags(ctx, &mut w);
    if !listed {
        return Err(format!("{id}: no such file").into());
    }
    Ok(id)
}

pub(super) fn check_user_image(ctx: &Ctx, id: &LiveId) -> Result<(), ApiError> {
    let LiveId::User { kind, .. } = id else { return Err(format!("{id}: not a user image").into()) };
    listed_user_id(ctx, &id.to_string(), *kind).map(|_| ())
}

fn file_of(ctx: &Ctx, w: &mut crate::host::world::World, id: &UserId) -> Result<String, ApiError> {
    let now = w.now;
    let listing = w.game.files.listing(&ctx.package, id.kind(), now, true)?;
    Ok(listing.find(id.name()).ok_or_else(|| format!("{id}: no such file"))?.file.clone())
}

fn remove(ctx: &Ctx, _: &Lua, a: Args) -> Result<Vec<Ret>, ApiError> {
    let id = own_user_id(ctx, a.str(0).ok_or("no id")?)?;
    let host = ctx.host()?;
    let mut w = host.lock();
    if in_use(&w, &ctx.package, &id) {
        return Err(format!("{id} replaces content now (content.clearOverride first)").into());
    }
    let file = file_of(ctx, &mut w, &id)?;
    let result = w.game.files.folder(&ctx.package)?.remove(id.kind(), &file);
    w.game.files.forget_listing(&ctx.package, id.kind());
    result?;
    Ok(vec![Ret::Bool(true)])
}

fn rename(ctx: &Ctx, _: &Lua, a: Args) -> Result<Vec<Ret>, ApiError> {
    let id = own_user_id(ctx, a.str(0).ok_or("no id")?)?;
    let name = a.str(1).ok_or("no name")?;
    let new = UserId::new(&ctx.package, id.kind(), name)?;
    let host = ctx.host()?;
    let mut w = host.lock();
    if in_use(&w, &ctx.package, &id) {
        return Err(format!("{id} replaces content now (content.clearOverride first)").into());
    }
    let now = w.now;
    let listing = w.game.files.listing(&ctx.package, id.kind(), now, true)?;
    let file = listing.find(id.name()).ok_or_else(|| format!("{id}: no such file"))?.file.clone();
    if listing.find(name).is_some() {
        return Err(format!("{new} exists").into());
    }
    let extension = file.rsplit_once('.').map_or("", |(_, e)| e).to_string();
    let result = w.game.files.folder(&ctx.package)?.rename(id.kind(), &file, &format!("{name}.{extension}"));
    w.game.files.forget_listing(&ctx.package, id.kind());
    result?;
    Ok(vec![Ret::Str(new.to_string())])
}

fn in_use(w: &crate::host::world::World, package: &str, id: &UserId) -> bool {
    let Some(overrides) = w.game.files.overrides.get(package) else { return false };
    overrides.values().any(|o| match o {
        OverrideFrom::User { kind, file } => {
            *kind == id.kind() && file.rsplit_once('.').is_some_and(|(n, _)| n == id.name())
        }
        OverrideFrom::Own(_) | OverrideFrom::Generated { .. } => false,
    })
}

fn title_text(title: &str) -> String {
    title.chars().filter(|c| !c.is_control()).collect::<String>().trim().to_string()
}

fn pick(ctx: &Ctx, lua: &Lua, a: Args) -> Result<Vec<Ret>, ApiError> {
    let kind = match a.field(0, "kind") {
        Some(super::Arg::Str(k)) => declared(ctx, k)?,
        _ => return Err("options.kind: image, audio or movie".into()),
    };
    let also = match a.field(0, "also") {
        Some(super::Arg::Str(k)) => Some(declared(ctx, k)?).filter(|&k| k != kind),
        _ => None,
    };
    let title = match a.field(0, "title") {
        Some(super::Arg::Str(t)) => title_text(t),
        _ => String::new(),
    };
    let f = a.func(1).ok_or("no function")?;
    let host = ctx.host()?;
    {
        let w = host.lock();
        if !w.game.files.has_root() {
            return Err("the game keeps no player files here".into());
        }
        w.game.files.pick_allowed(&ctx.package, w.now)?;
    }
    let callback = super::meta::callback(lua, f)?;
    let mut w = host.lock();
    if w.running(&ctx.package).is_none() {
        return Err("the package is not running".into());
    }
    let now = w.now;
    w.game.files.pick_allowed(&ctx.package, now)?;
    let request = w.game.files.start_pick(&ctx.package, callback, now);
    w.game.orders.files.picks.push(PickOrder { request, package: ctx.package.clone(), kind, also, title });
    Ok(vec![Ret::Bool(true)])
}

fn override_id(ctx: &Ctx, _: &Lua, a: Args) -> Result<Vec<Ret>, ApiError> {
    let target = a.str(0).ok_or("no id")?.parse::<ContentId>().map_err(|e| ApiError::Refused(e.to_string()))?;
    let source = a.str(1).ok_or("no source")?;
    if !ssx_content::runtime::KINDS.contains(&target.kind()) {
        return Err(format!(
            "{target}: a {} is not presentation (textures, sounds, songs, movies)",
            target.kind().as_str()
        )
        .into());
    }
    let host = ctx.host()?;
    let mut w = host.lock();
    if !is_movie_slot(&target) && !w.game.catalog.ids.contains_key(&target) {
        return Err(format!("{target}: no source provides it").into());
    }
    let (from, kind) = if source.contains(":user/") {
        let id = own_user_id(ctx, source)?;
        let file = file_of(ctx, &mut w, &id)?;
        (OverrideFrom::User { kind: id.kind(), file }, user_kind(id.kind()))
    } else if source.contains(":generated/") {
        let id = LiveId::parse(source).map_err(|e| ApiError::Refused(format!("{source}: {e}")))?;
        let LiveId::Generated { package, name } = &id else { return Err(format!("{id}: not an image").into()) };
        if *package != ctx.package {
            return Err(format!("{id}: another package's image").into());
        }
        if !w.game.views.exists(&id) {
            return Err(format!("{id}: no such image (image.renderModel or img:publish first)").into());
        }
        (OverrideFrom::Generated { name: name.clone() }, Kind::Texture)
    } else {
        let id = source.parse::<ContentId>().map_err(|e| ApiError::Refused(format!("{source}: {e}")))?;
        if id.namespace() != ctx.package {
            return Err(format!("{id}: not an id of the package's own").into());
        }
        if !w.game.catalog.ids.contains_key(&id) {
            return Err(format!("{id}: no source provides it").into());
        }
        let kind = id.kind();
        (OverrideFrom::Own(id), kind)
    };
    if !fits(&target, kind) {
        return Err(format!("{target}: a {} cannot replace it", kind.as_str()).into());
    }
    let mine = w.game.files.overrides.entry(ctx.package.clone()).or_default();
    if !mine.contains_key(&target) && mine.len() >= MAX_OVERRIDES {
        return Err(format!("the package holds {MAX_OVERRIDES} run-time overrides (the most)").into());
    }
    mine.insert(target, from);
    let now = mine.clone();
    w.game.orders.files.overrides.insert(ctx.package.clone(), now);
    Ok(vec![Ret::Bool(true)])
}

fn clear_override(ctx: &Ctx, _: &Lua, a: Args) -> Result<Vec<Ret>, ApiError> {
    let target = a.str(0).ok_or("no id")?.parse::<ContentId>().map_err(|e| ApiError::Refused(e.to_string()))?;
    let host = ctx.host()?;
    let mut w = host.lock();
    let Some(mine) = w.game.files.overrides.get_mut(&ctx.package) else { return Ok(vec![Ret::Bool(false)]) };
    if mine.remove(&target).is_none() {
        return Ok(vec![Ret::Bool(false)]);
    }
    let now = mine.clone();
    w.game.orders.files.overrides.insert(ctx.package.clone(), now);
    if is_movie_slot(&target) && w.game.files.paused.as_deref() == Some(ctx.package.as_str()) {
        w.game.files.paused = None;
        w.game.orders.files.slot_paused.push((ctx.package.clone(), false));
    }
    if w.game.files.as_is.get_mut(&ctx.package).is_some_and(|s| s.remove(&target)) {
        w.game.orders.files.slot_graded.push((ctx.package.clone(), target, true));
    }
    Ok(vec![Ret::Bool(true)])
}

fn set_graded(ctx: &Ctx, _: &Lua, a: Args) -> Result<Vec<Ret>, ApiError> {
    let target = a.str(0).ok_or("no id")?.parse::<ContentId>().map_err(|e| ApiError::Refused(e.to_string()))?;
    let graded = a.bool(1).ok_or("no graded")?;
    if !is_background(&target) {
        return Err(format!(
            "{target}: not a background of the menus (ava:movie/fe_background, {})",
            ssx_content::runtime::BACKGROUND_TEXTURE
        )
        .into());
    }
    let host = ctx.host()?;
    let mut w = host.lock();
    let holds = w.game.files.overrides.get(&ctx.package).is_some_and(|o| o.contains_key(&target));
    if !holds {
        return Err(format!("{target}: the package does not replace it (content.override first)").into());
    }
    let mine = w.game.files.as_is.entry(ctx.package.clone()).or_default();
    let changed = if graded { mine.remove(&target) } else { mine.insert(target.clone()) };
    if changed {
        w.game.orders.files.slot_graded.push((ctx.package.clone(), target, graded));
    }
    Ok(vec![Ret::Bool(true)])
}

fn set_paused(ctx: &Ctx, _: &Lua, a: Args) -> Result<Vec<Ret>, ApiError> {
    let target = a.str(0).ok_or("no id")?.parse::<ContentId>().map_err(|e| ApiError::Refused(e.to_string()))?;
    let paused = a.bool(1).ok_or("no paused")?;
    if !is_movie_slot(&target) {
        return Err(format!("{target}: not a movie slot (ava:movie/fe_background)").into());
    }
    let host = ctx.host()?;
    let mut w = host.lock();
    let holds = w.game.files.overrides.get(&ctx.package).is_some_and(|o| o.contains_key(&target));
    if !holds {
        return Err(format!("{target}: the package does not replace it (content.override first)").into());
    }
    w.game.files.paused = paused.then(|| ctx.package.clone());
    w.game.orders.files.slot_paused.push((ctx.package.clone(), paused));
    Ok(vec![Ret::Bool(true)])
}

fn get_profile(ctx: &Ctx, _: &Lua, a: Args) -> Result<Vec<Ret>, ApiError> {
    let key = a.str(0).ok_or("no key")?;
    let host = ctx.host()?;
    let caps = host.limits.storage;
    let mut w = host.lock();
    let store = profile_store(&mut w, &ctx.package, &caps)?;
    Ok(vec![store.get(key).map_or(Ret::Nil, Ret::Value)])
}

fn set_profile(ctx: &Ctx, _: &Lua, a: Args) -> Result<Vec<Ret>, ApiError> {
    let key = a.str(0).ok_or("no key")?;
    let value = match a.value(1) {
        Value::Nil => None,
        v => Some(super::copy(&v, &ValueLimits::STORAGE)?),
    };
    let host = ctx.host()?;
    let caps = host.limits.storage;
    let mut w = host.lock();
    let store = profile_store(&mut w, &ctx.package, &caps)?;
    store.set(key, value.as_ref(), &caps)?;
    Ok(vec![])
}

fn profile_store<'a>(
    w: &'a mut crate::host::world::World,
    package: &str,
    caps: &crate::host::limits::StorageCaps,
) -> Result<&'a mut crate::host::storage::Store, ApiError> {
    if w.running(package).is_none() {
        return Err("the package is not running".into());
    }
    let crate::host::world::World { game, writer, .. } = w;
    let store = game.files.profile_store(package, writer.as_ref(), caps)?;
    if let Some(why) = &store.unavailable {
        return Err(format!("this package has no store for the profile: {why}").into());
    }
    Ok(store)
}

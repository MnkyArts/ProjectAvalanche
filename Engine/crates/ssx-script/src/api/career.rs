use mlua::{Lua, Value};
use ssx_content::item::generated::GeneratedId;
use ssx_content::rules::{NAMES, RULES, RuleValue, SwitchError};
use ssx_content::{ContentId, Kind};

use super::{ApiError, Args, Ctx, NameKind, Need, Param, Ret, Sides, Spec, Ty};
use crate::host::game::career::{CareerOp, CareerOrder, Named};
use crate::host::game::state::ShellView;
use crate::value::NetValue;

const fn spec(
    name: &'static str,
    needs: Need,
    params: &'static [Param],
    returns: &'static [Ty],
    call: super::Imp,
) -> Spec {
    Spec { name, sides: Sides::Client, api: 2, params, rest: None, returns, needs, call }
}

const fn p(name: &'static str, ty: Ty) -> Param {
    Param { name, ty }
}

const ID: Ty = Ty::Name(NameKind::ContentId);
const RIDER: Ty = Ty::Opt(&ID);
const ITEM: Ty = Ty::Str { max: 256 };
// PORT(choice): the balance has no cap (`Profile::add_credits` saturates at 0 and i64::MAX), so a script sets or moves
// it by any whole number its number holds exactly (Luau's numbers are doubles: 2⁵³); the console's
// `Profile_AddCredits` 0x824A9DF8 takes a 32-bit int and clamps the balance to 0 … 0x7FFFFFFF.
const CREDITS: Ty = Ty::Int { min: 0, max: 1 << 53 };
const CHANGE: Ty = Ty::Int { min: -(1 << 53), max: 1 << 53 };
const XP: Ty = Ty::Int { min: 0, max: i32::MAX as i64 };
const LEVEL: Ty = Ty::Int { min: 1, max: 15 };
const SLOT: Ty = Ty::Opt(&Ty::Int { min: 0, max: 15 });
const REASON: Ty = Ty::Str { max: crate::host::game::career::MAX_REASON };
const QUEUED: &[Ty] = &[Ty::Opt(&Ty::Int { min: 1, max: 1 << 53 }), Ty::Opt(&REASON)];

pub static SPECS: &[Spec] = &[
    spec("career.setCredits", Need::Career, &[p("credits", CREDITS)], QUEUED, set_credits),
    spec("career.addCredits", Need::Career, &[p("amount", CHANGE)], QUEUED, add_credits),
    spec("career.setRiderXp", Need::Career, &[p("rider", RIDER), p("xp", XP)], QUEUED, set_rider_xp),
    spec("career.setRiderLevel", Need::Career, &[p("rider", RIDER), p("level", LEVEL)], QUEUED, set_rider_level),
    spec("career.grantItem", Need::Career, &[p("id", ITEM)], QUEUED, grant_item),
    spec("career.removeItem", Need::Career, &[p("id", ITEM)], QUEUED, remove_item),
    spec("career.equip", Need::Career, &[p("id", ITEM), p("slot", SLOT)], QUEUED, equip),
    spec("career.buy", Need::Career, &[p("id", ITEM)], QUEUED, buy),
    spec("career.sell", Need::Career, &[p("id", ITEM)], QUEUED, sell),
    spec("career.buyLevel", Need::Career, &[p("rider", RIDER)], QUEUED, buy_level),
    spec(
        "rules.set",
        Need::Rules,
        &[p("name", Ty::Enum(&NAMES)), p("value", Ty::Value)],
        &[Ty::Bool, Ty::Opt(&REASON)],
        rules_set,
    ),
    spec("rules.get", Need::Rules, &[p("name", Ty::Enum(&NAMES))], &[Ty::Value], rules_get),
];

pub const RECORDS: &[(&str, &[(&str, Ty)])] = &[];

fn refused(reason: String) -> Result<Vec<Ret>, ApiError> {
    Ok(vec![Ret::Nil, Ret::Str(crate::env::cap(&reason, crate::host::game::career::MAX_REASON))])
}

fn id_of(a: &Args, i: usize, kinds: &[Kind]) -> Result<Option<ContentId>, String> {
    let Some(s) = a.str(i) else { return Ok(None) };
    let id = s.parse::<ContentId>().map_err(|e| e.to_string())?;
    if !kinds.contains(&id.kind()) {
        return Err(format!("{id} is not a rider, gear or board id"));
    }
    Ok(Some(id))
}

pub(super) fn closed(shell: &ShellView) -> Option<String> {
    if shell.session {
        return Some("the profile is not changed in a network session".into());
    }
    if !matches!(shell.state, "main_menu" | "menu") {
        return Some(format!("the profile is changed only in the menus (the game is in {})", shell.state));
    }
    None
}

pub(super) fn order(ctx: &Ctx, op: CareerOp) -> Result<Vec<Ret>, ApiError> {
    let host = ctx.host()?;
    let mut w = host.lock();
    if let Some(why) = closed(&w.game.frame.shell) {
        return refused(why);
    }
    let now = w.now;
    if let Err(e) = w.game.career.take(&ctx.package, false, now) {
        return refused(e);
    }
    let id = w.game.career.next_id();
    w.game.orders.career.writes.push(CareerOrder { package: ctx.package.clone(), id, op });
    Ok(vec![Ret::Num(id as f64), Ret::Nil])
}

fn set_credits(ctx: &Ctx, _: &Lua, a: Args) -> Result<Vec<Ret>, ApiError> {
    order(ctx, CareerOp::SetCredits(a.int(0).ok_or("no credits")?))
}

fn add_credits(ctx: &Ctx, _: &Lua, a: Args) -> Result<Vec<Ret>, ApiError> {
    order(ctx, CareerOp::AddCredits(a.int(0).ok_or("no amount")?))
}

fn set_rider_xp(ctx: &Ctx, _: &Lua, a: Args) -> Result<Vec<Ret>, ApiError> {
    let rider = match id_of(&a, 0, &[Kind::Character]) {
        Ok(r) => r,
        Err(e) => return refused(e),
    };
    order(ctx, CareerOp::SetRiderXp { rider, xp: a.int(1).ok_or("no xp")? })
}

fn set_rider_level(ctx: &Ctx, _: &Lua, a: Args) -> Result<Vec<Ret>, ApiError> {
    let rider = match id_of(&a, 0, &[Kind::Character]) {
        Ok(r) => r,
        Err(e) => return refused(e),
    };
    order(ctx, CareerOp::SetRiderLevel { rider, level: a.int(1).ok_or("no level")? })
}

fn item(ctx: &Ctx, a: &Args) -> Result<Result<Named, String>, ApiError> {
    let s = a.str(0).ok_or("no id")?;
    if GeneratedId::is_generated_text(s) {
        let g = GeneratedId::parse(s).map_err(|e| ApiError::Refused(format!("{s:?}: {e}")))?;
        let host = ctx.host()?;
        let w = host.lock();
        let known = if g.is_stock() {
            w.game.frame.front_end.as_ref().is_some_and(|f| f.items.offers.iter().any(|o| o.id == g))
        } else {
            w.game.frame.profile.as_ref().is_some_and(|p| p.generated.iter().any(|o| o.id == g))
        };
        if !known {
            let what = if g.is_stock() { "no such offer on the store's lists" } else { "no such item in the profile" };
            return Ok(Err(format!("{g}: {what}")));
        }
        return Ok(Ok(Named::Generated(g)));
    }
    if ssx_content::item::ItemId::is_item_text(s) {
        let id = ssx_content::item::ItemId::parse(s).map_err(|e| ApiError::Refused(format!("{s:?}: {e}")))?;
        if id.package() != ctx.package {
            return Ok(Err(format!("{id}: another package's item")));
        }
        let host = ctx.host()?;
        let w = host.lock();
        if !w.game.frame.profile.as_ref().is_some_and(|p| p.made.iter().any(|m| m.id == id)) {
            return Ok(Err(format!("{id}: no such item in the profile")));
        }
        return Ok(Ok(Named::Item(id)));
    }
    let id = s.parse::<ContentId>().map_err(|e| ApiError::Refused(format!("{s:?}: {e}")))?;
    if !matches!(id.kind(), Kind::Character | Kind::Gear | Kind::Board) {
        return Ok(Err(format!("{id} is not a rider, gear or board id")));
    }
    Ok(Ok(Named::Content(id)))
}

fn with_item(ctx: &Ctx, a: &Args, op: fn(Named) -> CareerOp) -> Result<Vec<Ret>, ApiError> {
    match item(ctx, a)? {
        Ok(id) => order(ctx, op(id)),
        Err(e) => refused(e),
    }
}

fn grant_item(ctx: &Ctx, _: &Lua, a: Args) -> Result<Vec<Ret>, ApiError> {
    if a.str(0).is_some_and(GeneratedId::is_generated_text) {
        return refused("a generated item is not granted (buy its offer)".into());
    }
    with_item(ctx, &a, CareerOp::Grant)
}

fn remove_item(ctx: &Ctx, _: &Lua, a: Args) -> Result<Vec<Ret>, ApiError> {
    with_item(ctx, &a, CareerOp::Remove)
}

fn buy(ctx: &Ctx, _: &Lua, a: Args) -> Result<Vec<Ret>, ApiError> {
    with_item(ctx, &a, CareerOp::Buy)
}

fn sell(ctx: &Ctx, _: &Lua, a: Args) -> Result<Vec<Ret>, ApiError> {
    with_item(ctx, &a, CareerOp::Sell)
}

fn equip(ctx: &Ctx, _: &Lua, a: Args) -> Result<Vec<Ret>, ApiError> {
    let slot = a.int(1).unwrap_or(0);
    match item(ctx, &a)? {
        Ok(item) => order(ctx, CareerOp::Equip { item, slot }),
        Err(e) => refused(e),
    }
}

fn buy_level(ctx: &Ctx, _: &Lua, a: Args) -> Result<Vec<Ret>, ApiError> {
    match id_of(&a, 0, &[Kind::Character]) {
        Ok(rider) => order(ctx, CareerOp::BuyLevel { rider }),
        Err(e) => refused(e),
    }
}

fn rule_value(v: &Value) -> Option<RuleValue> {
    match v {
        Value::Boolean(b) => Some(RuleValue::Bool(*b)),
        Value::Integer(i) => Some(RuleValue::Int(*i)),
        Value::Number(n) if n.is_finite() && n.fract() == 0.0 && n.abs() <= 1.0e15 => Some(RuleValue::Int(*n as i64)),
        Value::Number(n) => Some(RuleValue::Number(*n)),
        _ => None,
    }
}

fn rules_set(ctx: &Ctx, _: &Lua, a: Args) -> Result<Vec<Ret>, ApiError> {
    let name = a.str(0).ok_or("no name")?.to_string();
    let no = |reason: String| {
        Ok(vec![Ret::Bool(false), Ret::Str(crate::env::cap(&reason, crate::host::game::career::MAX_REASON))])
    };
    let Some(value) = rule_value(&a.value(1)) else {
        let reason = match RULES.iter().find(|r| r.name == name) {
            Some(r) => SwitchError::WrongValue { name: r.name, wanted: r.wanted },
            None => SwitchError::Unknown(name),
        };
        return no(reason.to_string());
    };
    let host = ctx.host()?;
    let mut w = host.lock();
    if w.game.frame.shell.session {
        return no("the rules are not changed in a network session".into());
    }
    let now = w.now;
    if let Err(e) = w.game.career.take(&ctx.package, true, now) {
        return no(e);
    }
    if let Err(e) = w.game.career.rules.set(&name, value, &ctx.package) {
        return no(e.to_string());
    }
    let rules = w.game.career.rules.clone();
    w.game.orders.career.rules = Some(rules);
    Ok(vec![Ret::Bool(true), Ret::Nil])
}

fn rules_get(ctx: &Ctx, _: &Lua, a: Args) -> Result<Vec<Ret>, ApiError> {
    let name = a.str(0).ok_or("no name")?;
    let host = ctx.host()?;
    let w = host.lock();
    Ok(vec![match w.game.career.rules.switches.get(name) {
        Some(RuleValue::Bool(b)) => Ret::Value(NetValue::Bool(b)),
        Some(RuleValue::Int(i)) => Ret::Value(NetValue::Number(i as f64)),
        Some(RuleValue::Number(x)) => Ret::Value(NetValue::Number(x)),
        None => Ret::Nil,
    }])
}

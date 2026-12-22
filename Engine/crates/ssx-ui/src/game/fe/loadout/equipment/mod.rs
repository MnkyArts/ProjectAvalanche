use ssx_assets::career::random::GameRandom;
use ssx_assets::career::store::purchase::{OfferPurchase, PurchaseError};

use crate::avm1::Ctx;
use crate::avm1::value::Value;
use crate::game::fe::inventory::{self, DropInfo, Inventory, UiItem, flag};
use crate::game::fe::{ActionParam, FeEnv, FrontEnd, screens};
use crate::game::loc::Localization;
use crate::game::values::id::EQUIPMENT_LIMITED_TIME_OFFER as LIMITED_TIME_OFFER;
use crate::game::values::{UiValue, UiValues};

mod actions;
mod data;
mod info;
pub mod package;
pub mod showcase;
#[cfg(test)]
mod tests;

pub use actions::*;
pub use data::*;
pub use info::*;

pub mod state {
    pub const HIDDEN: i32 = 0;
    pub const RIDER: i32 = 1;
    pub const GEAR: i32 = 2;
    pub const INVENTORY: i32 = 3;
    pub const READY: i32 = 4;
    pub const ADVANCE: i32 = 5;
    pub const READY_CATEGORY: i32 = 6;
    pub const MOVIES: i32 = 7;
    pub const HINT: i32 = 8;
}

pub const TUTORIAL_ITEMS: [u32; 2] = [0x8650_5C81, 0xE318_0443];
pub const SKYBOARDING_DROP: u32 = 0xC145_699A;
pub const GROUND_TUTORIAL_DROP: u32 = 0xB0F3_51A2;
pub const GROUND_TUTORIAL_BOARD: u32 = 0x371D_D13C;
pub const EQUIPMENT_HINT: u32 = 0xF47D_E822;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum List {
    Items,
    Store,
    Inventory,
}

#[derive(Clone, Debug, Default)]
pub struct Equipment {
    pub drop: u32,
    pub state: i32,
    /// PORT(choice): the pre-launch movie over (or skipped), the screen held black till the loading screen is up
    /// (the launch's save takes a moment, and the equipment screen came back for it).
    pub launch_cover: bool,
    pub category: i32,
    pub slot: i32,
    pub score: i32,
    pub rider_index: i32,
    pub last_rider: u32,
    pub rider_count: i32,
    pub list: Vec<UiItem>,
    pub store: Vec<UiItem>,
    pub inventory: Vec<UiItem>,
    pub inv_max: i32,
    pub inv_unselectable: i32,
    pub inv_first: i32,
    pub inv_focus: i32,
    pub inv_step: i32,
    pub inv_index: i32,
    pub pending: Option<(List, usize)>,
    pub gear_info: GearInfo,
    pub purchase_result: bool,
    pub online: i32,
    pub rider: u32,
    pub inv: Option<Box<Inventory>>,
    pub offer_ms: i32,
    offer_shown: Option<i64>,
    pub focus: Option<(List, usize)>,
    /// A port addition (the menus' 3-D rider showcase): the rider the list has highlighted (None: the chosen one,
    /// `rider_index`, until the list highlights another).
    pub highlight: Option<usize>,
    /// The 3D Rider Select mod: the gear list's hovered item (its list, its place in the full list), the suit or board
    /// the 3-D rider wears meanwhile (the hovered one: its kind, slot and item), and Y pressed on a suit or board
    /// (marking it favourite, or not) for the next update.
    pub hovered: Option<(List, usize)>,
    pub preview: Option<(usize, usize, (u32, u8))>,
    pub favourite_press: bool,
    /// The Custom Event Menus mod: the suit window's items all shown, six wide (View More chosen).
    pub expanded: bool,
    /// The Custom Event Menus mod: back from there, the window shrinking to eight (since then, `fe.time`): its list
    /// kept all the items till it has, so they go as it shrinks (as they come as it grows).
    pub collapsing: Option<f64>,
    /// The Custom Event Menus mod: the shop button (left of the Suit and the Board options) highlighted.
    pub shop_focus: bool,
    /// The Custom Event Menus mod: X pressed in the suit window, its items all shown (selling the hovered item), for
    /// the next update; and the item a first X asked to sell (a second X on it within a moment sells it), and when.
    pub sell_press: bool,
    pub sell_armed: Option<((u32, u8), f64)>,
    /// The Custom Event Menus mod: the shop's window (open), and its buttons pressed, for the next update.
    pub shop: Option<Box<Shop>>,
    pub shop_presses: Vec<ShopPress>,
    /// The Custom Event Menus mod: the shop asked open (or shut) while the menus still move (the options coming back,
    /// a window opening or shutting): since then (`fe.time`), held till they're still.
    shop_held: Option<f64>,
    /// The Custom Event Menus mod: since when (`fe.time`) the options have been up (the screen ready), and, the shop's
    /// window open, since when, and since when the menus haven't been showing it.
    ready_at: Option<f64>,
    /// The Custom Event Menus mod: the shop's window opened again (not shown by the menus the times before): how often.
    shop_retries: u8,
    /// The Custom Event Menus mod: when (`fe.time`) a rider was last picked (the menus then change over from the rider
    /// list to the options, taking no choices till they're done).
    rider_picked_at: Option<f64>,
    shop_opened_at: Option<f64>,
    shop_unseen_at: Option<f64>,
    /// The Custom Event Menus mod: when (`fe.time`) the shop was last opened and last shut; and the mouse's right
    /// button pressed in its list, on its way to the menus as B (the shop's then shut whole).
    shop_open_from: Option<f64>,
    shop_shut_at: Option<f64>,
    shop_shut_whole: bool,
    pub map: Option<(crate::game::fe::MapLaunch, i64)>,
}

/// The Custom Event Menus mod: the shop's window: the kind it lists (0 suits, 1 boards, 2 gear, 3 mods) at a rarity
/// (suits: glowing ones or not), its kinds' buttons (left of its list: highlighted or not, which one), its items (as
/// made, and as listed), and the option highlighted before it opened.
#[derive(Clone, Debug, Default)]
pub struct Shop {
    pub kind: i64,
    pub rarity: i64,
    pub glow: bool,
    pub on_buttons: bool,
    pub button: i64,
    pub items: Vec<ssx_assets::career::store::StoreItem>,
    pub ui: Vec<UiItem>,
    pub category: i32,
    /// A suit or board chosen to buy, its perks dropped down over it (one, or none, chosen buys it).
    pub perk_menu: Option<PerkMenu>,
    /// The suits' jacket picked (its place in the jackets' list, its description's key): the list its pants (with
    /// it) meanwhile; none, the jackets.
    pub suit_top: Option<(usize, u32)>,
    /// The Custom Event Menus mod: the boards in pictures of the player's own listed (their files), after the "+" tile
    /// (the boards' list's first item), the newest first.
    pub custom: Vec<String>,
    /// The Custom Event Menus mod: the suits' jackets listed with the "+" tile first (custom suits), and the player's
    /// own suits' pictures after it (their files), the newest first.
    pub suit_plus: bool,
    pub custom_suits: Vec<String>,
}

/// The shop's perks' drop-down: the suit or board (its place in the list), it with each perk (and with none first)
/// as it would be bought, each one's name and price shown, and the one highlighted.
#[derive(Clone, Debug)]
pub struct PerkMenu {
    pub index: usize,
    pub items: Vec<ssx_assets::career::store::StoreItem>,
    pub labels: Vec<(String, String)>,
    pub cursor: usize,
    /// What it picks ("Type", "Perk"), over its rows.
    pub title: String,
    /// Which of the drop-downs it is, of how many ("1/2"), when there's more than one.
    pub step: String,
    /// Its rows types (a board's, its perk picked next; gear's, bought).
    pub types: bool,
    /// A board's type picked: the types' drop-down, to go back to (B).
    pub back: Option<Box<PerkMenu>>,
    /// A board's drop-down (the Custom Event Menus mod): its own rows (its type, its perk, its glow, and buying it),
    /// or one of their lists; none, a suit's or gear's.
    pub part: FormPart,
    /// The board as picked so far (its rows' and its lists' alike: the lists' drop-downs keep it to go back to).
    pub form: Option<Box<BoardForm>>,
    /// Its glow wanted: its colour picked on a wheel (its hue and saturation, 0 to 1) and its brightness on a slider
    /// under it (0 to 1), its one row the glow taken.
    pub wheel: Option<(f32, f32, f32)>,
    /// The colour wheel's part the keys and pad move in: 0 the wheel, 1 its strength's slider, 2 its rows.
    pub focus: u8,
    /// A custom suit's drop-down (the Custom Event Menus mod): the suit as picked so far.
    pub suit: Option<Box<SuitForm>>,
    /// A numbered suit's perks' list: the suit with none (Y).
    pub none: Option<ssx_assets::career::store::StoreItem>,
}

/// A custom suit being made (the Custom Event Menus mod): its name, the suit bought (the rider's default suit, as the
/// shop makes it at the rarity shown), and its look (its pieces' colours; its picture, if it's an imported suit).
#[derive(Clone, Debug)]
pub struct SuitForm {
    pub name: String,
    pub item: ssx_assets::career::store::StoreItem,
    /// Its perks (none first): each one's name and the suit made so; and the one picked.
    pub perks: Vec<(String, ssx_assets::career::store::StoreItem)>,
    pub perk_at: usize,
    /// Its colour window up beside its rows (one of its swatches was chosen): it follows the swatch highlighted.
    pub palette: bool,
    /// What a perk adds to its price, as its perks' list shows it.
    pub perk_more: String,
    pub look: ssx_core::custom_suits::Look,
    /// Its rows' pieces, and the parts (colours) of each piece's design listed in its row (none: not known, the whole
    /// piece), as shown.
    pub rows: Vec<(usize, Vec<usize>)>,
    /// The colour's wheel as it opened (its hue, saturation, brightness): confirmed as it is, a part left as it was
    /// (its own colour) stays so.
    pub wheel_start: Option<(f32, f32, f32)>,
}

impl SuitForm {
    /// The suit as it'd be bought: with the perk picked.
    fn chosen(&self) -> &ssx_assets::career::store::StoreItem {
        self.perks.get(self.perk_at).map_or(&self.item, |p| &p.1)
    }
}

/// A custom suit's row for a whole piece (its design's parts not known: all of them).
const ALL_PARTS: usize = usize::MAX;
/// A piece's colour's wheel's finish's sliders (where the keys are on them): its gloss (glossy to matte), its metal.
pub const GLOSS_FOCUS: u8 = 20;
pub const METAL_FOCUS: u8 = 21;

/// A colour wheel's drop-down with nothing highlighted (the mouse moved off what it was on): its colour the wheel's.
const NO_FOCUS: u8 = 40;

/// A colour wheel chosen (A on it): the keys move its mark (`focus` 0: only highlighted).
const WHEEL_ACTIVE: u8 = crate::render::WHEEL_ACTIVE;

/// Whether a wheel's keys are on its recent colours (from 3 on, below the finish's sliders').
fn is_recent(focus: u8) -> bool {
    (3..GLOSS_FOCUS).contains(&focus)
}

/// The finish the recent colour the keys are on was confirmed with, if they're on one that had one.
fn finish_focused(focus: u8) -> Option<(i8, u8)> {
    is_recent(focus).then(|| ssx_core::board_glow::recent_finish(usize::from(focus - 3))).flatten()
}

/// The colour of the swatch the keys are on (a recent one), if they're on one.
fn swatch_focused(focus: u8) -> Option<[u8; 3]> {
    if is_recent(focus) { ssx_core::board_glow::recent().get(usize::from(focus - 3)).copied() } else { None }
}

/// What a board's drop-down is (the Custom Event Menus mod): its own rows, or the list one of them opened.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FormPart {
    #[default]
    None,
    /// Its rows: Type, Perk, Glow and Purchase (on to `Buy`).
    Form,
    Types,
    Perks,
    /// The glow's colour wheel and strength (its rows Confirm and None).
    Palette,
    /// A custom suit's: what to make (Create Suit, Import Suit).
    SuitChoice,
    /// Its rows: each piece's colour, its Glow, its Perk and Purchase (on to `Buy`).
    Suit,
    /// A piece's colour on the wheel (one part of its design's, or all of it: `ALL_PARTS`), its brightness on the
    /// slider (its rows Confirm and Original).
    SuitWheel(usize, usize),
    /// Its glow's colour on the wheel (its rows Confirm and None).
    SuitGlow,
    /// Its perks: it with each, and with none first; one chosen, back to its rows.
    SuitPerks,
    /// A numbered suit's: its perks (the one picked ticked), then Purchase (the suit as picked).
    SuitBuy,
    /// Gear's: its types (the one picked ticked), then Purchase (it as picked).
    GearBuy,
    /// Any item's last drop-down: what it comes to, Purchase and Back.
    Buy,
}

/// A board being bought, as picked so far: its name as listed (no type), its types (the board made each) and the
/// one picked, its perks (with the type picked: each one's name and the board made so) and the one picked,
/// and its glow (its hue, saturation and strength), if it's to glow.
#[derive(Clone, Debug)]
pub struct BoardForm {
    pub name: String,
    pub types: Vec<(String, ssx_assets::career::store::StoreItem)>,
    pub type_at: usize,
    pub perks: Vec<(String, ssx_assets::career::store::StoreItem)>,
    pub perk_at: usize,
    pub glow: Option<(f32, f32, f32)>,
    /// A board in a picture of the player's: the picture (its file's name in the custom boards' folder).
    pub texture: Option<String>,
}

/// The glow's colour and strength (the wheel's hue, saturation and strength) as kept.
fn glow_of((h, s, _): (f32, f32, f32)) -> ssx_core::board_glow::Glow {
    // (always at full strength)
    let [r, g, bl] = ssx_core::board_glow::from_hsv(h, s, 1.0);
    [r, g, bl, ssx_core::board_glow::brightness(1.0)]
}

/// A board's name with its glow and type in it: before its last word ("Board"; "Legendary Board" becomes "Legendary
/// Glowing Speed Board"), its number (if any) kept after it.
/// What a custom board (in a picture of the player's) and a custom suit cost, whatever's picked for them.
const CUSTOM_BOARD_PRICE: i64 = 25_000_000;
const CUSTOM_SUIT_PRICE: i64 = 150_000;

/// A custom board's name from its picture's: "Board" after it, unless it already says "board" (a picture named
/// "Custom Board", or "Custom Board (2)": not "Custom Board Board").
pub fn custom_board_name(stem: &str) -> String {
    let head = match stem.rfind(" (") {
        Some(at) if stem.ends_with(')') => &stem[..at],
        _ => stem,
    };
    if head.split_whitespace().any(|w| w.eq_ignore_ascii_case("board")) {
        stem.to_string()
    } else {
        format!("{stem} Board")
    }
}

pub fn board_name(name: &str, kind: Option<&str>, glowing: bool) -> String {
    let (head, tail) = match name.rfind(" (") {
        Some(at) if name.ends_with(')') => (&name[..at], &name[at..]),
        _ => (name, ""),
    };
    let mut words: Vec<String> = head.split_whitespace().map(str::to_string).collect();
    let at = words.iter().rposition(|w| w.eq_ignore_ascii_case("board")).unwrap_or(words.len());
    let mut add: Vec<String> = Vec::new();
    if glowing {
        add.push("Glowing".to_string());
    }
    if let Some(k) = kind {
        add.push(k.to_string());
    }
    for (k, w) in add.into_iter().enumerate() {
        words.insert(at + k, w);
    }
    format!("{}{tail}", words.join(" "))
}

/// The prefix of a row's value that's a glow's swatch (`\u{1}rrggbbll`), not words.
pub const SWATCH: char = '\u{1}';

/// The shop's buttons pressed (for the next update, which has what they need).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShopPress {
    Open,
    Rarity,
    Glow,
    Kind(i64),
    /// A kind's button highlighted: its list shown, the highlight left on the buttons.
    Preview(i64),
    /// B in a window with no items (the menu, nothing in its list, doesn't go back itself).
    Back,
    /// A perk chosen in the drop-down (which): the suit or board bought with it.
    Perk(usize),
    /// RB (or LB, `false`) in a custom suit's colour's wheel: its colour kept, the next (or the last) swatch's wheel
    /// opened.
    Swatch(bool),
    /// A colour window left for the rows beside it, its colour kept: onto a row clicked (and its swatch, if on one), or
    /// just back onto its own (none).
    Beside(Option<(usize, Option<usize>)>),
    /// Y (or the wheel's click) on a board in the list: a favourite (listed first, starred), or not any more.
    Favourite,
    /// RB (or Delete) on one of the player's own boards in the list: its picture deleted (to the Recycle Bin), the
    /// board gone from the shop and the inventory.
    DeleteCustom,
}

/// The shop's kinds (its buttons, top to bottom): suits, boards, gear and mods.
pub const SHOP_KINDS: i64 = 4;

impl Equipment {
    pub(crate) fn screen_changes(&mut self, from: u32, to: u32) {
        use screens::id::{EQUIPMENT, EQUIPMENT_INVENTORY};
        if !matches!((from, to), (EQUIPMENT, EQUIPMENT_INVENTORY) | (EQUIPMENT_INVENTORY, EQUIPMENT)) {
            self.map = None;
        }
    }

    fn new_view(&mut self) {
        self.list.clear();
        self.store.clear();
        self.inventory.clear();
        (self.inv_max, self.inv_unselectable, self.inv_first, self.inv_focus) = (0, 0, 0, 0);
        (self.inv_step, self.inv_index) = (0, 0);
        self.pending = None;
        self.gear_info = GearInfo::default();
        self.offer_ms = 0;
        self.offer_shown = None;
        self.focus = None;
        self.set_expanded(false);
    }

    /// The suit window's items all shown (or back to eight); the window's drawing told.
    pub fn set_expanded(&mut self, on: bool) {
        self.expanded = on;
        self.collapsing = None;
        crate::render::set_gear_expanded(on);
    }

    pub fn rider_name(&self, fe: &FrontEnd) -> String {
        let forced = fe.career.event(self.drop).and_then(|e| e.forced.get(5).copied()).filter(|&k| k != 0);
        let luri = fe.profile.last_rider();
        let key = [Some(self.rider).filter(|&k| k != 0), forced, luri].into_iter().flatten().next().unwrap_or(0);
        fe.career.riders.iter().find(|r| r.key == key).map_or_else(|| "zoe".to_string(), |r| r.name.clone())
    }
}

/// The Custom Event Menus mod: how many suits, boards, gear or mods a rider's inventory holds (each kind).
pub const KIND_LIMIT: usize = 96;

/// How many items of the suit window's kind the inventory has (its empty slot not counted).
fn kind_count(fe: &FrontEnd) -> usize {
    fe.equipment.inv.as_ref().map_or(0, |i| i.inventory_list.iter().filter(|u| !u.has(flag::EMPTY)).count())
}

fn kind_of(category: i32) -> i64 {
    if category == 0 { inventory::RIDER } else { i64::from(category) - 1 }
}

fn drop_info(fe: &FrontEnd) -> Option<DropInfo> {
    DropInfo::of(&fe.career, &fe.profile, fe.equipment.drop)
}

fn inv(fe: &mut FrontEnd) -> Box<Inventory> {
    let mut inv = fe.equipment.inv.take().unwrap_or_else(|| Box::new(Inventory::new(&fe.career)));
    inv.gear_by_perk = fe.qol.gear_by_perk;
    inv
}

pub fn write_boosts(inv: &mut Inventory, values: &mut UiValues) {
    if std::mem::take(&mut inv.boosts_marked) {
        values.set(crate::game::values::id::BOOST_NOTIFICATION, UiValue::Boosts(inv.boosts.clone()));
    }
}

pub fn flow_equip(fe: &mut FrontEnd, env: &mut FeEnv, key: u32, slot: i64) {
    let mut inv = inv(fe);
    let taken = inv.equip_message(&fe.career, &mut fe.profile, fe.current_drop, key, 0, slot);
    write_boosts(&mut inv, env.values);
    fe.equipment.inv = Some(inv);
    fe.note(format!("equip {key:#010x} in slot {slot} (0x82577AB0){}", if taken { "" } else { ": not taken" }));
}

pub fn game_equip(fe: &mut FrontEnd, env: &mut FeEnv, key: u32, src: u8, slot: i64) {
    let mut inv = inv(fe);
    let taken = inv.equip_message(&fe.career, &mut fe.profile, fe.current_drop, key, src, slot);
    write_boosts(&mut inv, env.values);
    fe.equipment.inv = Some(inv);
    fe.note(format!("equip {key:#010x}/{src} in slot {slot} (0x8240F8B0){}", if taken { "" } else { ": not taken" }));
}

pub fn quick_category(fe: &mut FrontEnd, env: &mut FeEnv, category: i32) {
    let mut inv = inv(fe);
    inv.close_category(&fe.career, &fe.profile, kind_of(category), 0);
    fe.equipment.inv = Some(inv);
    set_category(fe, env, category);
}

pub fn owned_list(fe: &FrontEnd) -> &[UiItem] {
    fe.equipment.inv.as_ref().map_or(&[], |i| i.owned_list.as_slice())
}

pub fn launch_loadout(fe: &mut FrontEnd, env: &mut FeEnv, drop: u32) {
    fe.current_drop = drop;
    fe.messages.push(crate::game::fe::FeMessage::LoadoutRefresh);
    let mut inv = inv(fe);
    inv.now_ms = (fe.time * 1000.0) as i64;
    let rider = match fe.session_rider {
        Some(r) => inv.equip_rider_for_launch(&fe.career, &fe.profile, drop, r),
        None => inv.equip_for_launch(&fe.career, &fe.profile, drop),
    };
    let info = DropInfo::of(&fe.career, &fe.profile, drop);
    let before = inv.survival;
    let gear = inv.equip_required_for_launch(&fe.career, &fe.profile, env.loc, drop);
    let after = inv.survival;
    if let Some(score) = inv.survival_on(&fe.career, &fe.profile, drop) {
        env.values.set_int(SURVIVAL_SCORE, score);
    }
    write_boosts(&mut inv, env.values);
    fe.equipment.inv = Some(inv);
    fe.note(match rider {
        Some(r) => format!("0x17D251BE; the launch's rider {r:#010x} equipped with their saved loadout (0x82577AB0)"),
        None => format!("0x17D251BE; WARNING no rider for the launch on {drop:#010x} (none listed): nothing equipped"),
    });
    let Some(info) = info.filter(|i| !i.required.is_empty()) else { return };
    let put_on: Vec<String> =
        gear.equipped.iter().map(|&((k, s), slot)| format!("{k:#010x}/{s} in gear slot {slot}")).collect();
    fe.note(format!(
        "the drop's required equipment {:?}: put on [{}], survival score {before} -> {after}",
        info.required,
        put_on.join(", ")
    ));
    if !gear.unmet.is_empty() {
        fe.note(format!(
            "WARNING the launch's rider owns no item for the required equipment {:?}: riding without it, as past the \
             console's low-survival popup",
            gear.unmet
        ));
    }
}

pub fn launch_offered_rider(fe: &mut FrontEnd, env: &mut FeEnv, drop: u32) -> Option<u32> {
    fe.current_drop = drop;
    fe.equipment.drop = drop;
    fe.messages.push(crate::game::fe::FeMessage::LoadoutRefresh);
    let mut inv = inv(fe);
    inv.now_ms = (fe.time * 1000.0) as i64;
    let rider = inv.equip_offered_rider(&fe.career, &mut fe.profile, drop);
    if let Some(score) = inv.survival_on(&fe.career, &fe.profile, drop) {
        env.values.set_int(SURVIVAL_SCORE, score);
    }
    write_boosts(&mut inv, env.values);
    fe.equipment.inv = Some(inv);
    let Some(rider) = rider else {
        fe.note(format!("0x17D251BE; WARNING no rider listed on {drop:#010x}: nothing equipped"));
        return None;
    };
    fe.note(format!(
        "0x17D251BE; the equipment screen's rider {rider:#010x} equipped with their saved loadout (0x82497998)"
    ));
    if crate::game::fe::globe::TUTORIAL_DROPS.contains(&drop) || drop == crate::game::fe::globe::FINAL_DROP {
        fe.note("the scripted drop's suit and items (0x825FDC78)");
        scripted_drop_items(fe, env, rider, drop);
    }
    Some(rider)
}

// PORT(choice): a network session's launch (no equipment screen; the round runs on the server's clock, so nothing may
// wait for an answer) shows the console's low-survival warning — TXT_EQUIP_LOW_SURVIVAL_BODY with the launch's survival
// score, under the console's test (UI 0x6C below 30 without FE_POPUP_LOW_SURVIVE_NeverShowAgain, UI 0x9E) — as a notice
// row of the session's chat layer once the level shows it (its 10 s, nothing held, no answer taken). The console asks
// it at Start Run (0x825FB798 → go_to_low_survive_popup → equip_low_surival.pop: TXT_EQUIP_LOW_SURVIVAL_TITLE, Yes / No
// / Yes and never ask again, No the default): Yes launches without the gear (0x825FB788 → 0x825FB660), No stays on the
// equipment screen, the never-again's confirm sets 0x9E (0x825F7368 → 0x825F7308, saved in the profile's chunk 9).
#[cfg(feature = "net")]
pub fn session_low_survival(fe: &mut FrontEnd, env: &mut FeEnv, drop: u32) {
    if DropInfo::of(&fe.career, &fe.profile, drop).is_none() {
        return;
    }
    let score = env.values.int(SURVIVAL_SCORE);
    match low_survival_body(env.loc, env.values, score) {
        Some(body) => {
            fe.note(format!(
                "the console's low-survival popup (0x825FB798: survival score {score} < 30, never-show flag clear): \
                 its body kept as the session's launch notice"
            ));
            fe.ava.session.launch_notice = Some(body);
        }
        None => {
            let why =
                if score >= 30 { "the survival score is 30 or more" } else { "the never-show flag (0x9E) is set" };
            fe.note(format!("no low-survival popup for the launch (survival score {score}): {why}"));
            fe.ava.session.launch_notice = None;
        }
    }
}

fn set_category(fe: &mut FrontEnd, env: &mut FeEnv, category: i32) {
    let _lag = ssx_core::lag::part(|| "kind's own lists");
    let kind = kind_of(category);
    let mut inv = inv(fe);
    inv.now_ms = (fe.time * 1000.0) as i64;
    let drop = drop_info(fe);
    let ctx = inv.store_context(&fe.career, &fe.profile, drop.as_ref());
    inv.build_lists(&fe.career, &fe.profile, env.loc, drop.as_ref(), &ctx, kind);
    inv.build_selected_gear(&fe.career, &fe.profile, env.loc, drop.as_ref());
    env.values.set_int(0x6C, inv.survival);
    env.values.set_int(0x64, inv.inventory_size);
    let notes = [store_note(&inv, "built"), owned_note(&inv, "built")];
    fe.equipment.inv = Some(inv);
    for note in notes {
        fe.note(note);
    }
}

fn owned_note(inv: &Inventory, what: &str) -> String {
    let list: Vec<String> = inv.owned_list.iter().map(|u| format!("{:#x}/{}", u.key, u.src)).collect();
    format!("equipment: owned list {what} [{}]", list.join(", "))
}

fn store_note(inv: &Inventory, what: &str) -> String {
    let list: Vec<String> = inv.store_list.iter().map(|u| format!("{:#x}:{}", u.key, u.cost)).collect();
    let specials: Vec<Vec<String>> = (inv.store.stock.iter())
        .map(|l| l.iter().filter(|i| i.special).map(|i| format!("{:#x}@{}", i.id, i.expires_ms)).collect())
        .collect();
    format!(
        "equipment: store list {what} [{}], special shown {:x?}, the stock's specials by kind {specials:?}",
        list.join(", "),
        inv.store.shown_special
    )
}

fn loadout_refresh(fe: &mut FrontEnd, env: &mut FeEnv) {
    let mut inv = refresh_inventory(fe);
    write_boosts(&mut inv, env.values);
    fe.equipment.inv = Some(inv);
    set_category(fe, env, 0);
}

pub(super) fn refresh_inventory(fe: &mut FrontEnd) -> Box<Inventory> {
    let mut inv = inv(fe);
    let rider = fe.profile.last_rider().unwrap_or(0);
    inv.equip_rider(&fe.career, &fe.profile, fe.equipment.drop, rider);
    inv.now_ms = (fe.time * 1000.0) as i64;
    let drop = fe.equipment.drop;
    let force = fe.career.event(drop).is_some() && drop != inv.last_drop;
    if fe.career.event(drop).is_some() {
        inv.last_drop = drop;
    }
    let info = drop_info(fe);
    let ctx = inv.store_context(&fe.career, &fe.profile, info.as_ref());
    let data = inv.data.clone();
    inv.store.update(&data, &ctx, force, inv.now_ms);
    if force {
        inv.recommend_first = inv.store.rng.below(100) >= 50;
    }
    inv
}

pub fn activate(fe: &mut FrontEnd, env: &mut FeEnv) {
    fe.equipment.new_view();
    if ssx_core::icon_studio::enabled() {
        let boards = fe.career.descriptions.iter().filter(|d| d.slot == 0 && !d.icon.is_empty());
        inventory::warm_board_looks(boards.map(|d| ssx_core::icon_studio::icon_name(&d.icon)));
    }
    env.values.set_bool(0xEF, true);
    let eq = &mut fe.equipment;
    eq.state = env.values.int(0x62);
    if eq.state == 0 {
        fe.note("equipment: message 0x17D251BE (loadout refresh)");
        fe.messages.push(crate::game::fe::FeMessage::LoadoutRefresh);
        loadout_refresh(fe, env);
        env.values.set_int(0x6C, 0);
    }
    let eq = &mut fe.equipment;
    eq.score = env.values.int(0x6C);
    eq.category = env.values.int(0x5F);
    eq.slot = env.values.int(0x61);
    eq.last_rider = env.values.int(0x65) as u32;
    // A port fix: with no rider picked yet this session (the value starts at 0 at every launch), the character select
    // opens on the profile's last rider (its `LURI`, saved with the profile) rather than the first in the list.
    // (the rider last chosen as kept on disk first: the profile's is only as new as its last save)
    // (the mods' menus only: off, the game's first rider in the list)
    let kept =
        inventory::event_loadouts::last_rider().filter(|r| fe.career.riders.iter().any(|x| x.key == *r)).map(i64::from);
    if ssx_core::rider_showcase::enabled()
        && eq.last_rider == 0
        && let Some(last) =
            kept.or_else(|| fe.profile.attribs.get(&ssx_assets::career::profile::ATTRIB_LAST_RIDER).copied())
        && let Ok(last) = u32::try_from(last)
        && last != 0
    {
        eq.last_rider = last;
        env.values.set_int(0x65, last as i32);
    }
    eq.rider_count = env.values.int(0x60);
    for id in [0x5F, 0x61, 0x62, 0x60] {
        env.values.set_int(id, 0);
    }
    env.values.set_bool(0x6A, false);
    eq.online = env.values.int(0x22F);
    if eq.state == 0 {
        publish_list(fe, "dp_playable_characters");
        fe.publish.extend(
            [
                "dp_playable_characters_index",
                "dp_equipment_items_index",
                "dp_store_items_index",
                "dp_equipment_categories",
                "dp_equipment_categories_index",
            ]
            .map(String::from),
        );
        if fe.equipment.rider_count == 1 {
            ssx_core::rider_showcase::set_no_rider_step(true);
            select(fe, env, List::Items, 0);
            return;
        }
        ssx_core::rider_showcase::set_no_rider_step(false);
        fe.equipment.state = state::RIDER;
        fe.equipment.highlight = None;
        fe.publish.push("dp_screen_state".into());
        return;
    }
    fe.publish.extend(
        [
            "dp_equipment_items_index",
            "dp_store_items_index",
            "dp_selected_rider",
            "dp_equipment_categories",
            "dp_equipment_categories_index",
            "dp_screen_state",
        ]
        .map(String::from),
    );
}

/// The Custom Event Menus mod: the suit or board the rider wore sold: he puts on the first of the others he has (the
/// lists made again after).
pub(super) fn wear_another(fe: &mut FrontEnd, env: &mut FeEnv, sold: (u32, u8)) {
    let kind = kind_of(fe.equipment.category);
    if !matches!(kind, 0 | 1) {
        return;
    }
    let worn = fe.equipment.inv.as_ref().and_then(|i| i.equipped.get(kind as usize)).and_then(|l| l.first().copied());
    if worn != Some(sold) {
        return;
    }
    let next = fe.equipment.inv.as_ref().and_then(|i| {
        i.owned_list.iter().chain(&i.inventory_list).find(|u| (u.key, u.src) != sold && !u.has(flag::EMPTY)).cloned()
    });
    let Some(next) = next else { return };
    let slot = fe.equipment.slot;
    fe.equipment.slot = 0;
    equip_entry(fe, env, &next);
    fe.equipment.slot = slot;
    fe.note(format!("equipment: the worn one sold: {:#010x}/{} put on", next.key, next.src));
    set_category(fe, env, fe.equipment.category);
}

fn equip_entry(fe: &mut FrontEnd, env: &mut FeEnv, item: &UiItem) {
    let kind = kind_of(fe.equipment.category);
    equip_in(fe, env, kind, (item.key, item.src), fe.equipment.slot.max(0));
}

pub(super) fn equip_in(fe: &mut FrontEnd, env: &mut FeEnv, kind: i64, (key, src): (u32, u8), slot: i32) {
    let mut inv = inv(fe);
    if kind == inventory::RIDER {
        inv.now_ms = (fe.time * 1000.0) as i64;
        inv.select_rider(&fe.career, &fe.profile, fe.equipment.drop, key);
        fe.equipment.rider = key;
    } else {
        inv.equip(&fe.career, &fe.profile, kind, key, src, slot.max(0) as usize);
    }
    let save_slot = if kind == inventory::RIDER { 0 } else { slot.max(0) };
    if kind == inventory::RIDER
        || inv.equipped.get(kind as usize).and_then(|l| l.get(save_slot as usize)) == Some(&(key, src))
    {
        inv.save_slot(&fe.career, &mut fe.profile, kind, save_slot as usize, (key, src));
    }
    let drop = drop_info(fe);
    inv.survival = inv.survival_score(&fe.career, &fe.profile, drop.as_ref());
    inv.build_selected_gear(&fe.career, &fe.profile, env.loc, drop.as_ref());
    env.values.set_int(0x6C, inv.survival);
    write_boosts(&mut inv, env.values);
    fe.equipment.inv = Some(inv);
    fe.note(format!("equipment: equip {key:#010x}/{src} in kind {kind} slot {slot}"));
}

pub fn select(fe: &mut FrontEnd, env: &mut FeEnv, list: List, index: usize) {
    let entries = match list {
        List::Items => &fe.equipment.list,
        List::Store => &fe.equipment.store,
        List::Inventory => &fe.equipment.inventory,
    };
    let Some(item) = entries.get(index).cloned() else { return };
    equip_entry(fe, env, &item);
    fe.equipment.score = env.values.int(0x6C);
    if fe.equipment.category == 0 {
        fe.equipment.rider_picked_at = Some(fe.time);
        if fe.equipment.drop == crate::game::fe::globe::TUTORIAL_DROPS[0] {
            let mut inv = inv(fe);
            for (kind, key) in [(1, TUTORIAL_ITEMS[0]), (2, TUTORIAL_ITEMS[1])] {
                inv.equip(&fe.career, &fe.profile, kind, key, 0, 0);
            }
            fe.equipment.inv = Some(inv);
            fe.equipment.slot = 0;
            fe.equipment.state = state::ADVANCE;
            fe.equipment.category = 6;
            advance(fe, env);
            return;
        }
        fe.equipment.slot = 0;
        fe.equipment.state = state::HINT;
        fe.equipment.category = 1;
        env.values.set_bool(0x216, false);
        fe.note("equipment: message 0x93D1A7F2 (first-time equipment hint)");
        crate::game::fe::hint::request(fe, env, EQUIPMENT_HINT);
        return;
    }
    fe.equipment.set_expanded(false);
    if fe.equipment.state == state::INVENTORY {
        fe.equipment.state = state::READY_CATEGORY;
        save_state(fe, env);
        fe.go_to_screen(env, screens::id::EQUIPMENT);
        return;
    }
    fe.equipment.state = state::READY;
    fe.publish.extend(
        ["dp_screen_state", "dp_equipment_score", "dp_selected_rider", "dp_equipment_categories"].map(String::from),
    );
}

fn save_state(fe: &FrontEnd, env: &mut FeEnv) {
    let eq = &fe.equipment;
    env.values.set_int(0x5F, eq.category);
    env.values.set_int(0x61, eq.slot);
    env.values.set_int(0x62, eq.state);
    env.values.set_int(0x60, eq.rider_count);
}

/// The 3D Rider Select mod: the lists (their categories) whose items can be favourites: the suits', boards' and gear's,
/// and (the Custom Event Menus mod) the geotags'. Not the mods' (category 4).
pub(crate) fn favourite_kinds(category: i32) -> bool {
    matches!(category, 1..=3 | 5)
}

/// The Custom Event Menus mod: the suit window with its items all shown (View More chosen).
pub(crate) fn view_more_open(fe: &FrontEnd) -> bool {
    ssx_core::rider_showcase::enabled()
        && fe.screen == screens::id::EQUIPMENT
        && fe.equipment.state == state::GEAR
        && fe.equipment.expanded
        && fe.equipment.category != 0
}

/// How long a first X (Sell) waits for the second that sells (seconds).
pub(crate) const SELL_CONFIRM_SECS: f64 = 3.0;

/// The Custom Event Menus mod: X in the suit window, its items all shown, sells the hovered item (X again to confirm);
/// taken (not for the screen's script, whose X is Optimize) for the next update.
pub fn take_sell_press(fe: &mut FrontEnd, button: crate::game::input::Button) -> bool {
    if button != crate::game::input::Button::DigitalFour || !view_more_open(fe) {
        return false;
    }
    // (a drop-down open: its own X (a colour's Done), not the list's behind it)
    if perk_menu_open(fe) {
        return false;
    }
    // (the shop: X the next rarity)
    if fe.equipment.shop.is_some() {
        fe.equipment.shop_presses.push(ShopPress::Rarity);
        return true;
    }
    fe.equipment.sell_press = true;
    true
}

/// The Custom Event Menus mod: up on the suit window's top row goes to its bottom row (the same column, or the
/// nearest row above that has it), and down on its bottom (no item under the hovered one) to its top; taken (the
/// item highlighted by the window's drawing, next frame).
pub fn take_grid_wrap(fe: &mut FrontEnd, button: crate::game::input::Button) -> bool {
    use crate::game::input::Button;
    /// The suit window's columns, its items all shown.
    const COLUMNS: usize = 6;
    if !matches!(button, Button::DpadUp | Button::DpadDown) || !view_more_open(fe) {
        return false;
    }
    let Some((List::Items, at)) = fe.equipment.hovered else { return false };
    let n = fe.equipment.list.len();
    if n == 0 || at >= n {
        return false;
    }
    let to = if button == Button::DpadUp {
        if at >= COLUMNS {
            return false;
        }
        let rows = n.div_ceil(COLUMNS);
        let mut t = (rows - 1) * COLUMNS + at;
        while t >= n && t >= COLUMNS {
            t -= COLUMNS;
        }
        t
    } else {
        if at + COLUMNS < n {
            return false;
        }
        at % COLUMNS
    };
    if to == at || to >= n {
        return false;
    }
    crate::render::gear_goto(to);
    true
}

/// The 3D Rider Select mod: the lists whose hovered item the rider wears meanwhile on the 3D model (suits, boards and
/// gear).
pub(crate) fn preview_kinds(category: i32) -> bool {
    matches!(category, 1..=3)
}

/// The 3D Rider Select mod: Y on an owned suit or board (the gear list's, or the full list's) marks it favourite (or
/// not), listing it first; taken (not for the screen's script) for the next update.
pub fn take_suit_press(fe: &mut FrontEnd, button: crate::game::input::Button) -> bool {
    // (the shop: Y glowing suits or not (suits only); a board in its list marked favourite (or not))
    if button == crate::game::input::Button::DigitalThree && shop_window_open(fe) {
        // (a drop-down open (a colour wheel's: Y marks a favourite colour): its own)
        if fe.equipment.shop.as_ref().is_some_and(|s| s.perk_menu.is_some()) {
            return false;
        }
        if fe.equipment.shop.as_ref().is_some_and(|s| s.kind == 0 && s.rarity == inventory::SHOP_LEGENDARY) {
            fe.equipment.shop_presses.push(ShopPress::Glow);
        } else if fe.equipment.shop.as_ref().is_some_and(|s| s.kind == 1 && !s.on_buttons && s.perk_menu.is_none()) {
            fe.equipment.shop_presses.push(ShopPress::Favourite);
        }
        return true;
    }
    if !ssx_core::rider_showcase::enabled()
        || !favourite_kinds(fe.equipment.category)
        || button != crate::game::input::Button::DigitalThree
    {
        return false;
    }
    let gear = fe.screen == screens::id::EQUIPMENT && fe.equipment.state == state::GEAR;
    let full_list = fe.screen == 0x31 && fe.equipment.state == state::INVENTORY;
    if !gear && !full_list {
        return false;
    }
    fe.equipment.favourite_press = true;
    true
}

/// The Custom Event Menus mod: a suit window with nothing in its list (a rider's only suit worn, say): the menu
/// can't go back from it itself (B only plays its sound), so it's shut here.
fn empty_window(fe: &FrontEnd) -> bool {
    fe.screen == screens::id::EQUIPMENT
        && fe.equipment.state == state::GEAR
        && fe.equipment.shop.is_none()
        && fe.equipment.list.is_empty()
}

/// The shop's window with nothing in its list: as `empty_window`.
fn empty_shop(fe: &FrontEnd) -> bool {
    shop_window_open(fe)
        && fe.equipment.list.is_empty()
        && fe.equipment.shop.as_ref().is_some_and(|s| s.perk_menu.is_none())
}

/// B (the pad's, the keyboard's or the mouse's right button) in a suit window with no items: taken, the window shut.
/// And B with the shop asked open but held (the menus still moving): taken, the shop not opened after all (not the
/// menus' back out of the screen).
pub fn take_empty_back(fe: &mut FrontEnd, button: crate::game::input::Button) -> bool {
    // (the mods' menus only: off, B is the screen's script's, as the game has it)
    if button != crate::game::input::Button::DigitalTwo || !ssx_core::rider_showcase::enabled() {
        return false;
    }
    if shop_reachable(fe) && fe.equipment.shop_presses.contains(&ShopPress::Open) {
        fe.equipment.shop_presses.retain(|p| *p != ShopPress::Open);
        fe.equipment.shop_held = None;
        fe.play_sound(4);
        return true;
    }
    fe.equipment.shop_shut_whole = false;
    if shop_moving(fe) {
        fe.note("equipment: B with the shop's window still opening or shutting: none");
        return true;
    }
    if !empty_window(fe) && !empty_shop(fe) {
        return false;
    }
    if !fe.equipment.shop_presses.contains(&ShopPress::Back) {
        fe.play_sound(4);
        fe.equipment.shop_presses.push(ShopPress::Back);
    }
    true
}

/// How long at most B waits for the shop's window opening or shutting (seconds; nothing drawn, say).
const SHOP_MOVING_MAX_SECS: f64 = 1.2;

/// The shop's window still opening (the menus not showing it yet) or shutting (the options not all back): B then would
/// be taken by the menus as they change over, against what the game's done already: the menus left waiting for an
/// answer that doesn't come, the options gone.
fn shop_moving(fe: &FrontEnd) -> bool {
    let lately = |at: Option<f64>| at.is_some_and(|t| (0.0..SHOP_MOVING_MAX_SECS).contains(&(fe.time - t)));
    if shop_window_open(fe) {
        lately(fe.equipment.shop_open_from) && !crate::render::shop_window_drawn()
    } else {
        shop_reachable(fe) && lately(fe.equipment.shop_shut_at) && !crate::render::shop_settled()
    }
}

/// The mouse's right button in the shop's list (no perk being picked): the whole shop's to be shut rather than the
/// kinds' buttons gone back to. The press is the menus' still (their own B: they and the game go back together).
pub fn shop_right_click(fe: &mut FrontEnd) {
    let in_list =
        shop_window_open(fe) && fe.equipment.shop.as_ref().is_some_and(|s| !s.on_buttons && s.perk_menu.is_none());
    fe.equipment.shop_shut_whole = in_list;
}

/// The gear steps just come up (a rider chosen), nothing moved to on them yet: the menu has none of its options chosen
/// (Start Run's drawn highlighted, as it's where the highlight is), so A does nothing there till a direction's pressed.
static GEAR_STEPS_FRESH: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Presses put in for the player, one a frame (each with the device it came from).
static QUEUED_PRESSES: std::sync::Mutex<std::collections::VecDeque<(crate::game::input::Button, u8)>> =
    std::sync::Mutex::new(std::collections::VecDeque::new());

/// The gear steps come up (a rider chosen): nothing chosen on them yet.
pub fn gear_steps_entered() {
    GEAR_STEPS_FRESH.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// An option highlighted on the gear steps: the menu has one chosen.
pub fn gear_steps_moved() {
    GEAR_STEPS_FRESH.store(false, std::sync::atomic::Ordering::Relaxed);
}

/// A (a key, the pad or a click) on Start Run as the gear steps come up, before anything's been moved to: the menu
/// takes no A then, so the highlight's moved down and back up onto Start Run first (one press a frame), then A.
pub fn take_start_press(fe: &mut FrontEnd, button: crate::game::input::Button, device: u8) -> bool {
    use crate::game::input::Button;
    // (the mods' menus only)
    if button != Button::DigitalOne
        || !ssx_core::rider_showcase::enabled()
        || !GEAR_STEPS_FRESH.load(std::sync::atomic::Ordering::Relaxed)
        || fe.screen != screens::id::EQUIPMENT
        || !matches!(fe.equipment.state, state::READY | state::READY_CATEGORY | state::HINT)
        || fe.equipment.shop_focus
        || fe.equipment.shop.is_some()
        || !crate::render::start_run_lit()
    {
        return false;
    }
    gear_steps_moved();
    fe.note("equipment: A on Start Run with nothing chosen yet: down, up onto it, then A");
    if let Ok(mut q) = QUEUED_PRESSES.lock() {
        q.extend([(Button::DpadDown, device), (Button::DpadUp, device), (Button::DigitalOne, device)]);
    }
    true
}

/// The next press put in for the player (one a frame).
pub fn next_queued_press() -> Option<(crate::game::input::Button, u8)> {
    QUEUED_PRESSES.lock().ok().and_then(|mut q| q.pop_front())
}

/// The Custom Event Menus mod: the shop button highlighted (or not); the drawing told.
pub fn set_shop_focus(fe: &mut FrontEnd, on: bool) {
    if fe.equipment.shop_focus != on {
        fe.equipment.shop_focus = on;
        if on {
            fe.play_sound(0);
        }
    }
    crate::render::set_shop_focus(on);
}

/// Where the shop button can be: the equipment screen's options (the gear steps' menu, the suit window shut).
fn shop_reachable(fe: &FrontEnd) -> bool {
    ssx_core::rider_showcase::enabled()
        && fe.screen == screens::id::EQUIPMENT
        && matches!(fe.equipment.state, state::READY | state::READY_CATEGORY)
}

/// How long after a rider's picked the menus take no choices (seconds): they change over from the rider list to the
/// options (measured: their first answer to a press about 1.2 s after), and a mouse click choosing then (the shop
/// button, which the mouse reaches straight away) waits as the keys and the pad do.
const MOUSE_WAIT_AFTER_RIDER_SECS: f64 = 1.4;

/// Whether the mouse may choose on the equipment screen's options yet (not while the menus are still changing over
/// to them from the rider list).
pub fn mouse_may_choose(fe: &FrontEnd) -> bool {
    fe.equipment.rider_picked_at.is_none_or(|t| fe.time - t >= MOUSE_WAIT_AFTER_RIDER_SECS)
}

/// The shop chosen (A, or a click): its window opened (next update).
pub fn open_shop(fe: &mut FrontEnd) {
    if !shop_reachable(fe) || fe.equipment.shop_presses.contains(&ShopPress::Open) {
        return;
    }
    fe.play_sound(2);
    fe.equipment.shop_retries = 0;
    fe.equipment.shop_presses.push(ShopPress::Open);
}

/// The shop's window up (its list shown in the suit window).
pub fn shop_window_open(fe: &FrontEnd) -> bool {
    fe.equipment.shop.is_some() && fe.screen == screens::id::EQUIPMENT && fe.equipment.state == state::GEAR
}

/// A kind's button in the shop's window under the mouse: highlighted.
pub fn shop_button_hover(fe: &mut FrontEnd, kind: i64) {
    let mut moved = false;
    if let Some(shop) = fe.equipment.shop.as_mut().filter(|_| (0..SHOP_KINDS).contains(&kind)) {
        moved = !shop.on_buttons || shop.button != kind;
        shop.on_buttons = true;
        shop.button = kind;
    }
    if moved {
        fe.play_sound(0);
    }
}

/// The mouse off the shop's buttons (on its list): the list's highlight back.
pub fn shop_buttons_left(fe: &mut FrontEnd) {
    if let Some(shop) = fe.equipment.shop.as_mut() {
        shop.on_buttons = false;
    }
}

/// A kind's button in the shop's window chosen (A, or a click): its list shown (next update).
pub fn shop_button_choose(fe: &mut FrontEnd, kind: i64) {
    if fe.equipment.shop.is_some() && (0..SHOP_KINDS).contains(&kind) {
        fe.play_sound(2);
        fe.equipment.shop_presses.push(ShopPress::Kind(kind));
    }
}

/// The Custom Event Menus mod: the D-pad and A in the shop's window, taken (not for the screen's script): on its
/// kinds' buttons (where it opens), up and down between them, A into a kind's list (B from a list back to the
/// buttons; from the buttons, the shop shut).
pub fn take_shop_window_press(fe: &mut FrontEnd, button: crate::game::input::Button) -> bool {
    use crate::game::input::Button;
    if !shop_window_open(fe) {
        return false;
    }
    let hovered = fe.equipment.hovered.filter(|h| h.0 == List::Items).map(|h| h.1);
    let empty = fe.equipment.list.is_empty();
    let Some(shop) = fe.equipment.shop.as_mut() else { return false };
    let _ = (hovered, empty);
    // (a suit's or board's perks dropped down: up and down between them, A buys it with the one highlighted, B (or
    // left and right) shuts it; nothing else gets through to the list)
    if let Some(menu) = shop.perk_menu.as_mut() {
        let n = menu.items.len().max(1);
        // (the glow's colour wheel: on the wheel, its mark moved the way pressed (held, it keeps going), A to take the
        // colour and go on to the strength's slider; on the slider, left and right weaker and stronger, up back to the
        // wheel, down (or A) onto the rows (Confirm, None), where A chooses. X no glow, B back; the bumpers or
        // triggers its strength anywhere)
        if menu.wheel.is_some() {
            // (the recent colours right under the wheel (`focus` 3 on): left and right between them (each shown on the
            // 3-D rider as it's highlighted), A to take it. Under them a piece's colour has a brightness slider; a
            // glow's not (always at full strength))
            // (a piece's has its finish's sliders under that too (gloss to matte, metal): `GLOSS_FOCUS`,
            // `METAL_FOCUS`)
            let slider = matches!(menu.part, FormPart::SuitWheel(..));
            // (hair's colour no finish's sliders: its brightness's alone)
            let finishes = matches!(menu.part, FormPart::SuitWheel(p, _) if ssx_core::custom_suits::has_finish(p));
            let recents = ssx_core::board_glow::recent();
            // (under the wheel: the recent colours (if there are any), then the sliders, then the rows)
            let after_swatches = if slider { 1 } else { 2 };
            let above_recents = 0;
            let above_sliders = if recents.is_empty() { above_recents } else { 3 };
            let above_rows = match (slider, finishes) {
                (true, true) => METAL_FOCUS,
                (true, false) => 1,
                _ => above_sliders,
            };
            let finish_of = match menu.part {
                FormPart::SuitWheel(p, r) => Some((p, r)),
                _ => None,
            };
            // (Y on a piece's colour: as the suit has it (its own colour, its finish, no glow))
            if button == Button::DigitalThree
                && let FormPart::SuitWheel(p, r) = menu.part
                && let Some(form) = menu.suit.as_mut()
            {
                reset_part(&mut form.look, p, r);
                let own = part_own_colour(p, r).map_or(WHEEL_UNKNOWN, ssx_core::custom_suits::to_hsv);
                menu.wheel = Some(own);
                form.wheel_start = menu.wheel;
                if let Some(l) = menu.labels.iter_mut().find(|l| l.0 == "Glow") {
                    l.1 = "Off".to_string();
                }
                fe.play_sound(2);
                sync_perk_menu(fe);
                return true;
            }
            // (LB and RB on a piece's colour: kept as it is, on to the last or the next swatch's)
            if slider && matches!(button, Button::LeftBumper | Button::RightBumper) {
                fe.equipment.shop_presses.push(ShopPress::Swatch(button == Button::RightBumper));
                return true;
            }
            // (its Confirm row: the last)
            let confirm = menu.labels.iter().position(|(l, _)| l == "Confirm").unwrap_or(n - 1);
            let Some((hue, sat, bright)) = menu.wheel.as_mut() else { return true };
            let focus = &mut menu.focus;
            let cursor = &mut menu.cursor;
            let mut look = menu.suit.as_mut().map(|f| &mut f.look);
            let mut moved = true;
            // (a finish's slider moved a step: the part's (and every part coloured with it))
            let mut bump = |which: u8, step: i32| {
                let (Some((p, r)), Some(look)) = (finish_of, look.as_deref_mut()) else { return };
                let (g, m) = part_finish(look, p, r);
                let f = if which == GLOSS_FOCUS {
                    // (normal at the slider's left, glossy to its right: its value from 0 down to -100 (a matte one
                    // from before taken as normal))
                    ((i32::from(g).min(0) - step).clamp(-100, 0) as i8, m)
                } else {
                    (g, (i32::from(m) + step).clamp(0, 100) as u8)
                };
                set_part_finish(look, p, r, f);
            };
            match (button, *focus) {
                // (A on the chosen wheel: past the recent colours (down still reaches them), onto the sliders (a glow's
                // none: onto Confirm); A on a slider: the next one, the last onto Confirm)
                (Button::DigitalOne, WHEEL_ACTIVE) if slider => *focus = 1,
                (Button::DigitalOne, 1) if finishes => *focus = GLOSS_FOCUS,
                (Button::DigitalOne, f) if f == GLOSS_FOCUS => *focus = METAL_FOCUS,
                (Button::DigitalOne, f) if f == WHEEL_ACTIVE || f == 1 || f == METAL_FOCUS => {
                    *focus = 2;
                    *cursor = confirm;
                }
                (Button::DpadLeft, f) if f == GLOSS_FOCUS || f == METAL_FOCUS => bump(f, -2),
                (Button::DpadRight, f) if f == GLOSS_FOCUS || f == METAL_FOCUS => bump(f, 2),
                (Button::DpadUp, f) if f == GLOSS_FOCUS => *focus = 1,
                (Button::DpadUp, f) if f == METAL_FOCUS => *focus = GLOSS_FOCUS,
                (Button::DpadDown, f) if f == GLOSS_FOCUS => *focus = METAL_FOCUS,
                (Button::DpadDown, f) if f == METAL_FOCUS => {
                    *focus = 2;
                    *cursor = 0;
                }
                // (nothing highlighted (the mouse moved off): any key back onto the wheel)
                (b, NO_FOCUS) if !matches!(b, Button::DigitalTwo | Button::DigitalFour) => *focus = 0,
                // (B on the chosen wheel: off it, only highlighted, the keys free to go down to the recent colours and
                // the rest; B again goes back)
                (Button::DigitalTwo, WHEEL_ACTIVE) => *focus = 0,
                // (the wheel highlighted: A chooses it again, down goes on under it)
                (Button::DigitalOne, 0) => *focus = WHEEL_ACTIVE,
                (Button::DpadDown, 0) => {
                    *focus = if recents.is_empty() { after_swatches } else { 3 };
                    *cursor = 0;
                }
                // (left off the wheel or its rows: back onto the rows beside it, the colour kept)
                (Button::DpadLeft, 0 | 2) => {
                    perk_menu_beside(fe, None);
                    return true;
                }
                (Button::DpadRight | Button::DpadUp, 0) => moved = false,
                // (the wheel chosen (as it opens): the directions move its mark; A goes on past it)
                (Button::DpadLeft | Button::DpadRight | Button::DpadUp | Button::DpadDown, WHEEL_ACTIVE) => {
                    // (a tap: the mark's place moved a small step (held, it glides: `perk_wheel_glide`))
                    const STEP: f32 = 0.025;
                    let (dx, dy) = match button {
                        Button::DpadLeft => (-STEP, 0.0),
                        Button::DpadRight => (STEP, 0.0),
                        Button::DpadUp => (0.0, -STEP),
                        _ => (0.0, STEP),
                    };
                    (*hue, *sat) = wheel_moved(*hue, *sat, dx, dy);
                }
                (Button::DpadLeft, 1) => *bright = (*bright - 0.015).max(0.0),
                (Button::DpadRight, 1) => *bright = (*bright + 0.015).min(1.0),
                (Button::DpadUp, 1) => *focus = above_sliders,
                (Button::DpadDown, 1) if finishes => *focus = GLOSS_FOCUS,
                (Button::DpadDown, 1) => {
                    *focus = 2;
                    *cursor = 0;
                }
                // (the recent colours)
                (Button::DpadLeft, f) if is_recent(f) => *focus = (f - 1).max(3),
                (Button::DpadRight, f) if is_recent(f) => *focus = (f + 1).min(2 + recents.len() as u8),
                (Button::DpadUp, f) if is_recent(f) => *focus = above_recents,
                (Button::DpadDown, f) if is_recent(f) => {
                    *focus = after_swatches;
                    *cursor = 0;
                }
                (Button::DigitalOne, f) if is_recent(f) => {
                    // (taken: the wheel at it, its finish with it; onto its brightness (a glow's none: onto Confirm))
                    if let Some(finish) = finish_focused(f).filter(|_| finishes)
                        && let (Some((p, r)), Some(look)) = (finish_of, look)
                    {
                        set_part_finish(look, p, r, finish);
                    }
                    if let Some(c) = swatch_focused(f) {
                        let (h, sv, v) = ssx_core::custom_suits::to_hsv(c);
                        (*hue, *sat) = (h, sv);
                        if slider {
                            *bright = v;
                        }
                    }
                    *focus = if slider { 1 } else { 2 };
                    // (Confirm: under a part's glow's toggle)
                    *cursor = confirm;
                }
                // (the rows)
                (Button::DpadUp, _) if *cursor == 0 => *focus = above_rows,
                (Button::DpadUp, _) => *cursor -= 1,
                (Button::DpadDown, _) => *cursor = (*cursor + 1).min(n - 1),
                (Button::DpadLeft | Button::DpadRight, _) => moved = false,
                (Button::DigitalOne, _) => {
                    let at = *cursor;
                    perk_menu_choose(fe, at);
                    return true;
                }
                // (X: done, the colour as it's set (Confirm), from anywhere in it)
                (Button::DigitalFour, _) => {
                    perk_menu_choose(fe, confirm);
                    return true;
                }
                // (Y: no glow (a glow's colour window's; it has no row for it))
                (Button::DigitalThree, _) if !slider => {
                    perk_menu_choose(fe, NONE_ROW);
                    return true;
                }
                (Button::DigitalTwo, _) => {
                    perk_menu_back(fe);
                    return true;
                }
                _ => return true,
            }
            if moved {
                sync_perk_menu(fe);
            }
            return true;
        }
        // (a custom suit's rows: left and right between a piece's swatches (each part of its design's colour); up and
        // down onto another piece, on its swatch as near as it has)
        if menu.part == FormPart::Suit {
            let parts = |m: &PerkMenu, row: usize| {
                m.suit.as_ref().and_then(|f| f.rows.get(row)).map_or(1, |r| r.1.len().max(1))
            };
            match button {
                Button::DpadLeft | Button::DpadRight => {
                    // (past a piece's last swatch: on into the next piece's first; before its first, back to the
                    // last piece's last (not past the pieces onto Glow or Confirm))
                    let pieces = menu.suit.as_ref().map_or(0, |f| f.rows.len());
                    if menu.cursor >= pieces {
                        // (right off the Glow row: into the colour window beside it, if it's up)
                        if button == Button::DpadRight {
                            perk_window_enter(fe);
                        }
                        return true;
                    }
                    let most = parts(menu, menu.cursor) as u8 - 1;
                    let f = menu.focus.min(most);
                    let right = button == Button::DpadRight;
                    let (row, to) = if right && f == most && menu.cursor + 1 < pieces {
                        (menu.cursor + 1, 0)
                    } else if !right && f == 0 && menu.cursor > 0 {
                        (menu.cursor - 1, parts(menu, menu.cursor - 1) as u8 - 1)
                    } else if right {
                        (menu.cursor, (f + 1).min(most))
                    } else {
                        (menu.cursor, f.saturating_sub(1))
                    };
                    if (row, to) != (menu.cursor, menu.focus) {
                        menu.cursor = row;
                        menu.focus = to;
                        fe.play_sound(0);
                        sync_perk_menu(fe);
                    }
                    return true;
                }
                Button::DpadUp | Button::DpadDown => {
                    menu.cursor =
                        if button == Button::DpadUp { (menu.cursor + n - 1) % n } else { (menu.cursor + 1) % n };
                    let most = parts(menu, menu.cursor) as u8 - 1;
                    menu.focus = menu.focus.min(most);
                    fe.play_sound(0);
                    sync_perk_menu(fe);
                    return true;
                }
                // (Y: the swatch (or the glow) the keys are on as the suit has it)
                Button::DigitalThree => {
                    let (at, focus) = (menu.cursor, menu.focus);
                    let Some(form) = menu.suit.as_mut() else { return true };
                    let label = if let Some((p, swatches)) = form.rows.get(at).cloned() {
                        reset_part(&mut form.look, p, row_part(&swatches, focus));
                        // (and any row whose part is coloured with it)
                        let rows = form.rows.clone();
                        for (i, (p, swatches)) in rows.iter().enumerate() {
                            if let Some(l) = menu.labels.get_mut(i) {
                                *l = suit_row_label(&form.look, *p, swatches);
                            }
                        }
                        true
                    } else if at == form.rows.len() {
                        form.look.glow = None;
                        if let Some(l) = menu.labels.get_mut(at) {
                            l.1 = NO_GLOW.to_string();
                        }
                        true
                    } else if takes_none(menu) {
                        // (its perk: none)
                        perk_menu_choose(fe, NONE_ROW);
                        return true;
                    } else {
                        false
                    };
                    if label {
                        fe.play_sound(2);
                        sync_perk_menu(fe);
                    }
                    return true;
                }
                _ => {}
            }
        }
        match button {
            Button::DpadUp => menu.cursor = (menu.cursor + n - 1) % n,
            Button::DpadDown => menu.cursor = (menu.cursor + 1) % n,
            Button::DigitalOne => {
                let at = menu.cursor;
                perk_menu_choose(fe, at);
                return true;
            }
            Button::DigitalTwo | Button::DpadLeft => {
                perk_menu_back(fe);
                return true;
            }
            // (Y: none)
            Button::DigitalThree if takes_none(menu) => {
                perk_menu_choose(fe, NONE_ROW);
                return true;
            }
            // (right: nothing (it shut the drop-down before, a press too easily made by mistake; and not A's either: a
            // stray press mustn't buy))
            Button::DpadRight => return true,
            _ => return true,
        }
        fe.play_sound(0);
        sync_perk_menu(fe);
        return true;
    }
    if shop.on_buttons {
        match button {
            Button::DpadUp => shop.button = (shop.button + SHOP_KINDS - 1) % SHOP_KINDS,
            Button::DpadDown => shop.button = (shop.button + 1) % SHOP_KINDS,
            Button::DpadLeft => return true,
            // (A or right: into the kind's list (shown already), its first item highlighted)
            Button::DigitalOne | Button::DpadRight => {
                let k = shop.button;
                shop_button_choose(fe, k);
                return true;
            }
            _ => return false,
        }
        // (the highlighted kind's list shown straight away, the highlight staying on the buttons)
        let k = shop.button;
        fe.equipment.shop_presses.retain(|p| !matches!(p, ShopPress::Preview(_)));
        fe.equipment.shop_presses.push(ShopPress::Preview(k));
        fe.play_sound(0);
        return true;
    }
    // (RB on one of the player's own boards: deleted)
    if button == Button::RightBumper && take_shop_delete(fe) {
        return true;
    }
    // (in a list: not out onto the kinds' buttons (B goes back to them))
    false
}

/// The Custom Event Menus mod: RB (or the Delete key) on one of the player's own boards in the shop's boards list
/// deletes it; taken (for the next update) if one's highlighted.
pub fn take_shop_delete(fe: &mut FrontEnd) -> bool {
    if !shop_window_open(fe) {
        return false;
    }
    let hovered = fe.equipment.hovered.filter(|h| h.0 == List::Items).map(|h| h.1);
    // (and one of the player's own suits (imported) in the suits' jackets)
    let own = fe.equipment.shop.as_ref().is_some_and(|s| {
        let mine = match s.kind {
            1 => s.custom.len(),
            0 if s.suit_plus && s.suit_top.is_none() => s.custom_suits.len(),
            _ => 0,
        };
        !s.on_buttons && s.perk_menu.is_none() && hovered.is_some_and(|h| (1..=mine).contains(&h))
    });
    if own {
        fe.equipment.shop_presses.push(ShopPress::DeleteCustom);
    }
    own
}

/// The one of the player's own boards asked to be deleted (pressed once), and when.
static DELETE_ARMED: std::sync::Mutex<Option<(String, f64)>> = std::sync::Mutex::new(None);

/// The shop's highlighted board's (or suit's) picture, if it's one of the player's own (its drop-down shut); and
/// whether it's a suit's.
fn hovered_custom(fe: &FrontEnd) -> Option<(String, bool)> {
    let at = fe.equipment.hovered.filter(|h| h.0 == List::Items).map(|h| h.1)?;
    let s = fe.equipment.shop.as_ref().filter(|s| !s.on_buttons && s.perk_menu.is_none())?;
    match s.kind {
        1 => s.custom.get(at.checked_sub(1)?).cloned().map(|f| (f, false)),
        0 if s.suit_plus && s.suit_top.is_none() => s.custom_suits.get(at.checked_sub(1)?).cloned().map(|f| (f, true)),
        _ => None,
    }
}

/// The highlighted one of the player's own boards deleted: its picture to the Recycle Bin (the folder looked at
/// again once it's gone: the board out of the shop's list and the inventory).
fn shop_delete_custom(fe: &mut FrontEnd) {
    let Some((file, suit)) = hovered_custom(fe) else { return };
    let what = if suit { "suit" } else { "board" };
    // (pressed twice: the first asks ("Confirm Delete"), the second, within a few seconds, deletes)
    let now = fe.time;
    let armed = DELETE_ARMED
        .lock()
        .ok()
        .and_then(|a| a.clone())
        .is_some_and(|(f, t)| f == file && now - t <= SELL_CONFIRM_SECS);
    if let Ok(mut a) = DELETE_ARMED.lock() {
        *a = (!armed).then(|| (file.clone(), now));
    }
    if !armed {
        fe.note(format!("equipment: the shop: custom {what} {file:?}: delete again to confirm"));
        fe.play_sound(0);
        return;
    }
    let deleted = if suit { ssx_core::custom_suits::recycle(&file) } else { ssx_core::custom_boards::recycle(&file) };
    fe.note(format!("equipment: the shop: custom {what} {file:?} {}", if deleted { "deleted" } else { "not deleted" }));
    if deleted {
        fe.play_sound(2);
    }
}

/// The shop's rarities' names (as the store numbers them).
fn rarity_name(r: i64) -> &'static str {
    match r {
        0 => "Common",
        1 => "Normal",
        2 => "Rare",
        3 => "Epic",
        _ => "Legendary",
    }
}

/// The shop's window opened (as a suit window is: its list the suits).
fn shop_open(fe: &mut FrontEnd, env: &mut FeEnv) {
    if !shop_reachable(fe) {
        return;
    }
    let category = fe.equipment.category;
    set_shop_focus(fe, false);
    // (on its kinds' buttons, the suits' first: a kind chosen there, its list)
    fe.equipment.shop = Some(Box::new(Shop {
        category,
        rarity: inventory::SHOP_LEGENDARY,
        on_buttons: true,
        // (glowing suits or not, as last left)
        glow: SHOP_GLOW.load(std::sync::atomic::Ordering::Relaxed),
        ..Default::default()
    }));
    (fe.equipment.shop_open_from, fe.equipment.shop_shut_whole) = (Some(fe.time), false);
    fe.equipment.state = state::GEAR;
    fe.equipment.slot = 0;
    fe.equipment.set_expanded(true);
    fe.equipment.hovered = None;
    shop_fill(fe, env, 0);
    fe.publish.push("dp_screen_state".into());
    fe.note("equipment: the shop opened");
}

/// Y on a board in the shop's list (the one highlighted): marked favourite (starred), or not any more; the list's order
/// as it is (the boards grouped as ever).
fn shop_favourite(fe: &mut FrontEnd, env: &mut FeEnv) {
    let Some(shop) = fe.equipment.shop.as_ref().filter(|s| s.kind == 1 && !s.on_buttons) else { return };
    let Some(at) = fe.equipment.hovered.filter(|h| h.0 == List::Items).map(|h| h.1) else { return };
    // (the "+" tile and the player's own boards: not favourites (they're first anyway))
    if at <= shop.custom.len() {
        return;
    }
    let Some(picture) = shop.items.get(at).map(|s| s.descriptions[0]) else { return };
    let on = inventory::favorites::toggle_shop_board(picture);
    fe.note(format!("equipment: the shop's board {picture:#010x} {}", if on { "a favourite" } else { "no favourite" }));
    fe.play_sound(2);
    // (the list again, the favourites at its top; the highlight kept where it was in it (the next board there now), so
    // one after another can be made favourites down the list)
    shop_fill(fe, env, 1);
    let n = fe.equipment.shop.as_ref().map_or(0, |s| s.ui.len());
    if n > 0 {
        crate::render::gear_goto(at.min(n - 1));
    }
}

/// The shop's kinds' buttons' names, top to bottom.
const SHOP_KIND_NAMES: [&str; 4] = ["Suits", "Boards", "Gear", "Mods"];
/// The item information while a kind's button is highlighted (its title that kind's name, the rest blank), and the
/// item's it stands in for (put back once off the buttons, till another item's highlighted).
static SHOP_TITLE_OVER: std::sync::Mutex<Option<(GearInfo, GearInfo)>> = std::sync::Mutex::new(None);

/// The shop's kinds' buttons highlighted (keys, pad or mouse): the item information (at the bottom) cleared, its
/// title the kind's name; off them (into the list, the shop shut), the item's own back.
fn shop_button_title(fe: &mut FrontEnd) {
    let want = fe
        .equipment
        .shop
        .as_ref()
        .filter(|s| s.on_buttons && shop_window_open(fe))
        .and_then(|s| usize::try_from(s.button).ok())
        .and_then(|b| SHOP_KIND_NAMES.get(b))
        .map(|n| n.to_string());
    let Ok(mut over) = SHOP_TITLE_OVER.lock() else { return };
    let now = fe.equipment.gear_info.clone();
    match want {
        Some(name) => {
            // (the item's own information (it may have changed beneath, another list filled), kept to put back)
            let saved = match over.take() {
                Some((shown, saved)) if shown == now => saved,
                _ => now.clone(),
            };
            let mut blank = saved.clone();
            blank.set("strItem", Field::Str(name));
            for k in ["price", "description", "strHelp", "recommendText", "levelString", "gamerTagCallout"] {
                blank.set(k, Field::Str(String::new()));
            }
            for k in [
                "isPurchaseable",
                "isLevelPurchaseable",
                "isSellable",
                "showStats",
                "showLevel",
                "isRecommended",
                "isNew",
                "isEquipped",
                "isMystery",
            ] {
                blank.set(k, Field::Bool(false));
            }
            for k in ["itemStatTypes", "itemStatValues", "itemStatPercs", "itemStatNames", "itemStatDescription"] {
                blank.set(k, Field::Array(Vec::new()));
            }
            if blank != now {
                fe.equipment.gear_info = blank.clone();
                fe.publish.push("dp_selected_gear_info".into());
            }
            *over = Some((blank, saved));
        }
        None => {
            if let Some((shown, saved)) = over.take()
                && shown == now
            {
                fe.equipment.gear_info = saved;
                fe.publish.push("dp_selected_gear_info".into());
            }
        }
    }
}

/// The shop's suits glowing or not, as last left (the shop opens so again).
static SHOP_GLOW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The shop's list of a kind (at its rarity, or the nearest it has; suits glowing or not).
fn shop_fill(fe: &mut FrontEnd, env: &mut FeEnv, kind: i64) {
    if let Some(shop) = fe.equipment.shop.as_mut() {
        shop.perk_menu = None;
        // (another kind: its suits' jacket picked forgotten)
        if shop.kind != kind {
            shop.suit_top = None;
        }
    }
    let category = i32::try_from(kind).unwrap_or(0) + 1;
    fe.equipment.category = category;
    // (the rider's own lists of the kind: the count of them, what's equipped)
    set_category(fe, env, category);
    let Some(shop) = fe.equipment.shop.as_ref() else { return };
    let (want, glow) = (shop.rarity, shop.glow);
    let Some(inv) = fe.equipment.inv.as_ref() else { return };
    let rarities = inv.shop_rarities(&fe.career, &fe.profile, env.loc, kind, glow);
    let rarity = if rarities.contains(&want) {
        want
    } else {
        rarities.iter().copied().min_by_key(|r| (r - want).abs()).unwrap_or(want)
    };
    // (suits: their jackets first, then (one picked) its pants)
    let top = fe.equipment.shop.as_ref().and_then(|s| s.suit_top).filter(|_| kind == 0);
    let pick = match (kind, top) {
        (0, Some((_, key))) => inventory::SuitPick::Pants(key),
        (0, None) => inventory::SuitPick::Tops,
        _ => inventory::SuitPick::All,
    };
    let lag = ssx_core::lag::part(|| "shop list made");
    let mut list = inv.shop_list_with(&fe.career, &fe.profile, env.loc, kind, rarity, glow, pick);
    let mut pick = pick;
    if list.is_empty() && matches!(pick, inventory::SuitPick::Pants(_)) {
        pick = inventory::SuitPick::Tops;
        list = inv.shop_list_with(&fe.career, &fe.profile, env.loc, kind, rarity, glow, pick);
        if let Some(shop) = fe.equipment.shop.as_mut() {
            shop.suit_top = None;
        }
    }
    drop(lag);
    // (the Custom Event Menus mod: boards first the "+" tile (the folder for the player's own pictures), then a board
    // in each of those pictures (the newest first): each the list's first board drawn in it; the list's keys again,
    // in its new order)
    let custom = if kind == 1 && !list.is_empty() { ssx_core::custom_boards::list() } else { Vec::new() };
    if kind == 1
        && let Some(mut base) = list.first().cloned()
    {
        (base.0.cost, base.1.cost, base.2.cost) = (CUSTOM_BOARD_PRICE, CUSTOM_BOARD_PRICE, CUSTOM_BOARD_PRICE);
        let mut front = Vec::with_capacity(custom.len() + 1 + list.len());
        // (importing one is free: no price on the tile; its board is sold in the shop, at a custom board's price)
        let (mut s, mut u, mut r) = base.clone();
        (s.cost, u.cost, r.cost) = (0, 0, 0);
        u.name = PLUS_NAME.to_string();
        u.description = String::new();
        // (its picture a ready-made one (the pictures' own grey, a plus on it), among the HD icons: as big as theirs)
        if let Some(at) = u.asset.rfind('/') {
            u.asset = format!("{}{PLUS_ICON}.dds", &u.asset[..=at]);
        }
        r.name = u.name.clone();
        front.push((s, u, r));
        for file in &custom {
            let (s, mut u, mut r) = base.clone();
            u.name = custom_board_name(&ssx_core::custom_boards::stem(file));
            u.description = String::new();
            r.name = u.name.clone();
            if let Some(stem) = u.asset.strip_suffix(".dds").map(str::to_string) {
                u.asset = format!("{stem}{}.dds", ssx_core::custom_boards::tag(file));
            }
            front.push((s, u, r));
        }
        front.extend(list);
        list = front;
        for (i, (s, u, r)) in list.iter_mut().enumerate() {
            let k = inventory::SHOP_KEY + i as u32;
            (s.id, u.key, r.key) = (k, k, k);
        }
    }
    ssx_core::custom_boards::set_shop(
        custom.iter().enumerate().map(|(i, f)| (inventory::SHOP_KEY + 1 + i as u32, f.clone())).collect(),
    );
    // (the Custom Event Menus mod: the suits' jackets first the "+" tile (a custom suit: made, or imported), then a suit
    // in each of the player's own pictures (the newest first): each the rider's default suit (the list's first);
    // the list's keys again, in its new order)
    let suit_plus = kind == 0 && pick == inventory::SuitPick::Tops && !list.is_empty();
    let custom_suits = if suit_plus { ssx_core::custom_suits::list(&fe.equipment.rider_name(fe)) } else { Vec::new() };
    if suit_plus && let Some(mut base) = list.first().cloned() {
        (base.0.cost, base.1.cost, base.2.cost) = (CUSTOM_SUIT_PRICE, CUSTOM_SUIT_PRICE, CUSTOM_SUIT_PRICE);
        let glowing = base.2.name.to_lowercase().contains("glowing suit");
        let mut front = Vec::with_capacity(custom_suits.len() + 1 + list.len());
        let (s, mut u, mut r) = base.clone();
        // (no price on the tile: it's shown as the suit's made, or on the one imported)
        u.cost = 0;
        u.name = SUIT_PLUS_NAME.to_string();
        u.description = String::new();
        if let Some(at) = u.asset.rfind('/') {
            u.asset = format!("{}{PLUS_ICON}.dds", &u.asset[..=at]);
        }
        u.secondary.clear();
        r.name = u.name.clone();
        front.push((s, u, r));
        for file in &custom_suits {
            let (s, mut u, mut r) = base.clone();
            u.name = ssx_core::custom_suits::suit_name(&ssx_core::custom_suits::stem(file), glowing);
            u.description = String::new();
            r.name = u.name.clone();
            let look = ssx_core::custom_suits::Look { picture: Some(file.clone()), ..Default::default() };
            let tag = ssx_core::custom_suits::tag(&look);
            for path in [&mut u.asset, &mut u.secondary] {
                if let Some(stem) = path.strip_suffix(".dds").map(str::to_string) {
                    *path = format!("{stem}{tag}.dds");
                }
            }
            front.push((s, u, r));
        }
        front.extend(list);
        list = front;
        for (i, (s, u, r)) in list.iter_mut().enumerate() {
            let k = inventory::SHOP_KEY + i as u32;
            (s.id, u.key, r.key) = (k, k, k);
        }
    }
    let mut shop_suits = Vec::new();
    if suit_plus {
        shop_suits.push((inventory::SHOP_KEY, ssx_core::custom_suits::Look::default()));
        for (i, f) in custom_suits.iter().enumerate() {
            let look = ssx_core::custom_suits::Look { picture: Some(f.clone()), ..Default::default() };
            shop_suits.push((inventory::SHOP_KEY + 1 + i as u32, look));
        }
    }
    ssx_core::custom_suits::set_shop(shop_suits);
    let n = list.len();
    let mut records = Vec::with_capacity(n);
    if let Some(shop) = fe.equipment.shop.as_mut() {
        shop.kind = kind;
        shop.custom = custom;
        shop.suit_plus = suit_plus;
        shop.custom_suits = custom_suits;
        shop.rarity = rarity;
        (shop.items, shop.ui) = (Vec::with_capacity(n), Vec::with_capacity(n));
        for (s, u, r) in list {
            shop.items.push(s);
            shop.ui.push(u);
            records.push(r);
        }
    }
    // (its items' records, for one hovered to be worn on the 3D rider meanwhile)
    if let Some(inv) = fe.equipment.inv.as_mut() {
        inv.shop_records = records;
    }
    let glowing = kind == 0 && glow && rarity == inventory::SHOP_LEGENDARY;
    let part = match pick {
        inventory::SuitPick::Tops => " (jackets)",
        inventory::SuitPick::Pants(_) => " (pants)",
        inventory::SuitPick::All => "",
    };
    fe.note(format!(
        "equipment: the shop's {}{part} ({}{}): {n} items",
        ["suits", "boards", "gear", "mods"][kind.clamp(0, 3) as usize],
        rarity_name(rarity),
        if glowing { ", glowing" } else { "" }
    ));
    for n in inventory::take_type_notes() {
        fe.note(format!("equipment: {n}"));
    }
    fe.equipment.hovered = None;
    let _lag = ssx_core::lag::part(|| "shop list shown");
    data::publish_list(fe, "dp_equipment_items");
    // (the list from its start, its first item highlighted: the menu keeps its scroll from the last list otherwise
    // (a long list scrolled down, a short one after it showed its last item or two))
    fe.publish.push("dp_equipment_items_index".into());
}

/// The shop's window shut (back): the options again, the shop button highlighted.
pub(super) fn shop_close(fe: &mut FrontEnd, env: &mut FeEnv) {
    let Some(shop) = fe.equipment.shop.take() else { return };
    fe.equipment.shop_shut_at = Some(fe.time);
    crate::render::clear_perk_menu();
    crate::render::set_colour_wheel(None);
    ssx_core::board_glow::set_preview(None);
    ssx_core::custom_suits::set_preview(None);
    fe.equipment.preview = None;
    if let Some(inv) = fe.equipment.inv.as_mut() {
        inv.shop_records.clear();
    }
    fe.equipment.set_expanded(false);
    fe.equipment.hovered = None;
    fe.equipment.category = shop.category;
    set_category(fe, env, shop.category);
    fe.equipment.state = state::READY;
    fe.equipment.score = env.values.int(0x6C);
    // (the shop's last hovered item forgotten: the option's information what's equipped there)
    actions::show_selected(fe, env);
    fe.play_sound(4);
    fe.publish.extend(
        [
            "dp_screen_state",
            "dp_selected_rider",
            "dp_equipment_categories",
            "dp_equipment_categories_index",
            "dp_equipment_score",
        ]
        .map(String::from),
    );
    set_shop_focus(fe, true);
    fe.note("equipment: the shop shut");
}

/// The Custom Event Menus mod: a suit, board or piece of gear chosen in the shop: what to buy it as dropped down over
/// it (the list stays as it is): a board's or gear's type (a board's perk next), a suit's perk (it with each, and with
/// none first). False if there's nothing to pick (bought at once).
fn shop_pick_perk(fe: &mut FrontEnd, env: &mut FeEnv, index: usize) -> bool {
    let Some(base) = fe.equipment.shop.as_ref().and_then(|s| s.items.get(index)).cloned() else { return false };
    let kind = fe.equipment.shop.as_ref().map_or(-1, |s| s.kind);
    let Some(inv) = fe.equipment.inv.as_ref() else { return false };
    let menu = if kind == 1 {
        // (a board: one drop-down, its type, perk and glow picked in it, then bought)
        let types = inv.shop_types(&fe.career, env.loc, &base);
        let types = if types.len() > 1 { types } else { Vec::new() };
        // (no type picked yet: its stats shown once one is (they're the type's); it's bought once one is)
        let type_at = NO_TYPE;
        let typed = types.get(type_at).map_or_else(|| base.clone(), |t| t.1.clone());
        // (a board in a picture of the player's (after the "+" tile): that picture)
        let texture =
            fe.equipment.shop.as_ref().and_then(|s| index.checked_sub(1).and_then(|i| s.custom.get(i)).cloned());
        let perks = form_perks(inv, fe, env, &typed);
        let name = fe.equipment.shop.as_ref().and_then(|s| s.ui.get(index)).map(|u| u.name.clone()).unwrap_or_default();
        let form = BoardForm { name, types, type_at, perks, perk_at: 0, glow: None, texture };
        Some(form_menu(index, form, 0, env))
    } else if kind == 2 {
        let types = inv.shop_types(&fe.career, env.loc, &base);
        if types.len() > 1 {
            // (gear's: each type the same price, and Purchase under them: bought once one's picked)
            let mut labels: Vec<_> = types.iter().map(|(n, _)| (n.clone(), String::new())).collect();
            let mut items: Vec<_> = types.into_iter().map(|t| t.1).collect();
            let first = items[0].clone();
            labels.push(("Purchase".to_string(), env.loc.currency(first.cost, true)));
            items.push(first);
            let step = String::new();
            Some(PerkMenu {
                index,
                items,
                labels,
                cursor: 0,
                title: "Type".into(),
                step,
                types: true,
                back: None,
                part: FormPart::GearBuy,
                form: None,
                wheel: None,
                focus: 0,
                suit: None,
                none: None,
            })
        } else {
            None
        }
    } else if kind == 0 {
        let variants = inv.shop_perks(&fe.career, &fe.profile, env.loc, &base);
        perk_menu_of(variants, index, env.loc).map(|mut m| {
            // (with none: Y, not a row)
            m.labels.remove(0);
            let plain = m.items.remove(0);
            // (and Purchase under them: the suit as picked so far, with no perk till one is)
            m.labels.push(("Purchase".to_string(), env.loc.currency(plain.cost, true)));
            m.items.push(plain.clone());
            m.none = Some(plain);
            m.part = FormPart::SuitBuy;
            m
        })
    } else {
        None
    };
    for n in inventory::take_type_notes() {
        fe.note(format!("equipment: {n}"));
    }
    let Some(menu) = menu else { return false };
    fe.note(format!(
        "equipment: the shop: its {} dropped down over item {index} ({} choices)",
        menu.title,
        menu.items.len()
    ));
    if let Some(shop) = fe.equipment.shop.as_mut() {
        shop.perk_menu = Some(menu);
    }
    fe.play_sound(2);
    sync_perk_menu(fe);
    true
}

/// The perks' lists' title: what one adds is at its right.
const PERK_TITLE: &str = "Perk";
/// The value of a Glow row with no colour picked yet: a crossed-out swatch (`SWATCH` before it).
const NO_GLOW: &str = "\u{1}none";

/// What a choice adds to an item's price ("+" and the game's own credits).
fn added_price(loc: &mut Localization, more: i64) -> String {
    format!("{}{}", if more < 0 { '-' } else { '+' }, loc.currency(more.abs(), true))
}

/// An item's last drop-down: what it comes to as picked (`item`), Purchase and Back (to `back`, the drop-down it was
/// picked in; none, the list).
fn buy_menu(
    index: usize,
    item: ssx_assets::career::store::StoreItem,
    back: Option<Box<PerkMenu>>,
    loc: &mut Localization,
) -> PerkMenu {
    PerkMenu {
        index,
        step: loc.currency(item.cost, true),
        items: vec![item; 2],
        labels: ["Purchase", "Back"].map(|l| (l.to_string(), String::new())).to_vec(),
        cursor: 0,
        title: "Total".into(),
        // (a gear's type picked: its stats still shown)
        types: back.as_ref().is_some_and(|b| b.types),
        // (a board's glow, a custom suit's look: still shown on the 3-D rider)
        form: back.as_ref().and_then(|b| b.form.clone()),
        suit: back.as_ref().and_then(|b| b.suit.clone()),
        back,
        part: FormPart::Buy,
        wheel: None,
        focus: 0,
        none: None,
    }
}

/// The last drop-down (`buy_menu`) opened.
fn open_buy(
    fe: &mut FrontEnd,
    env: &mut FeEnv,
    index: usize,
    item: ssx_assets::career::store::StoreItem,
    back: Option<PerkMenu>,
) {
    fe.note(format!("equipment: the shop: item {index} as picked comes to {}: Purchase or Back", item.cost));
    let menu = buy_menu(index, item, back.map(Box::new), env.loc);
    if let Some(shop) = fe.equipment.shop.as_mut() {
        shop.perk_menu = Some(menu);
    }
    sync_perk_menu(fe);
}

/// The perks' drop-down for a suit or board (`index`, its place in the list): it with each perk, and with none first;
/// none if it has no perks to pick.
fn perk_menu_of(
    variants: Vec<(ssx_assets::career::store::StoreItem, UiItem, inventory::Record)>,
    index: usize,
    loc: &mut Localization,
) -> Option<PerkMenu> {
    if variants.len() <= 1 {
        return None;
    }
    let n = variants.len();
    // (what a perk adds: the same for each, once in the title's row)
    let step = added_price(loc, variants[1].0.cost - variants[0].0.cost);
    let mut items = Vec::with_capacity(n);
    let mut labels = Vec::with_capacity(n);
    for (i, (s, u, _)) in variants.into_iter().enumerate() {
        let name = perk_label(&u.description);
        // (the drop-down says "Perk" over its rows: not again in each)
        let name = match name.get(..5) {
            Some(head) if head.eq_ignore_ascii_case("perk:") => name[5..].trim().to_string(),
            _ => name,
        };
        let name = if i == 0 {
            "None".to_string()
        } else if name.is_empty() {
            format!("Perk {i}")
        } else {
            name
        };
        labels.push((name, String::new()));
        items.push(s);
    }
    Some(PerkMenu {
        index,
        items,
        labels,
        cursor: 0,
        title: PERK_TITLE.into(),
        step,
        types: false,
        back: None,
        part: FormPart::None,
        form: None,
        wheel: None,
        focus: 0,
        suit: None,
        none: None,
    })
}

/// A board's perks for the drop-down (with its type picked), or a custom suit's: each one's name ("None" first) and it
/// made so.
fn form_perks(
    inv: &Inventory,
    fe: &FrontEnd,
    env: &mut FeEnv,
    item: &ssx_assets::career::store::StoreItem,
) -> Vec<(String, ssx_assets::career::store::StoreItem)> {
    let variants = inv.shop_perks(&fe.career, &fe.profile, env.loc, item);
    match perk_menu_of(variants, 0, env.loc) {
        Some(m) => m.labels.into_iter().zip(m.items).map(|((n, _), s)| (n, s)).collect(),
        None => vec![("None".to_string(), item.clone())],
    }
}

/// What a perk (any of them) adds to a board's or custom suit's price, as its perks' list shows it.
fn perks_more(perks: &[(String, ssx_assets::career::store::StoreItem)], loc: &mut Localization) -> String {
    added_price(loc, perks.get(1).map_or(0, |p| p.1.cost - perks[0].1.cost))
}

/// A board's perks' list, opened from its Perk row (`back`, its rows).
fn form_perk_menu(
    index: usize,
    perks: &[(String, ssx_assets::career::store::StoreItem)],
    perk_at: usize,
    back: PerkMenu,
    loc: &mut Localization,
) -> PerkMenu {
    PerkMenu {
        index,
        // (none of them: Y, not a row)
        items: perks.iter().skip(1).map(|p| p.1.clone()).collect(),
        labels: perks.iter().skip(1).map(|p| (p.0.clone(), String::new())).collect(),
        cursor: perk_at.saturating_sub(1),
        title: PERK_TITLE.into(),
        step: perks_more(perks, loc),
        types: false,
        part: FormPart::Perks,
        form: back.form.clone(),
        suit: None,
        back: Some(Box::new(back)),
        wheel: None,
        focus: 0,
        none: None,
    }
}

/// The shop's gear type highlighted in its drop-down (the item's, the row's) as its information last showed it.
static GEAR_TYPE_SHOWN: std::sync::Mutex<Option<(usize, usize)>> = std::sync::Mutex::new(None);

/// The shop's gear: the type highlighted in its drop-down shown in the item's information (its stats, as that type's
/// made at the rider's level); the drop-down gone, none again (as the list shows it, its type not picked).
fn show_gear_type(fe: &mut FrontEnd, env: &mut FeEnv) {
    let menu = fe
        .equipment
        .shop
        .as_ref()
        .filter(|s| s.kind == ssx_assets::career::store::KIND_GEAR)
        .and_then(|s| s.perk_menu.as_ref())
        .filter(|m| m.types && m.form.is_none())
        // (on Purchase, no type picked yet: none's stats)
        .filter(|m| m.part != FormPart::GearBuy || m.cursor + 1 < m.items.len() || type_picked(m))
        .and_then(|m| Some((m.index, m.cursor, m.items.get(m.cursor)?.clone())));
    let Ok(mut shown) = GEAR_TYPE_SHOWN.lock() else { return };
    match menu {
        Some((index, row, item)) => {
            if *shown != Some((index, row)) {
                *shown = Some((index, row));
                drop(shown);
                show_board_stats(fe, env, index, Some(&item), None);
            }
        }
        None => {
            if let Some((index, _)) = shown.take() {
                drop(shown);
                show_board_stats(fe, env, index, None, None);
            }
        }
    }
}

/// Whether one of gear's types is picked (ticked) in its drop-down.
fn type_picked(m: &PerkMenu) -> bool {
    m.labels.iter().any(|l| l.1 == crate::render::PICKED)
}

/// A board's type not picked yet (`BoardForm::type_at`).
const NO_TYPE: usize = usize::MAX;

/// The Custom Event Menus mod: a shop's board's information (the list's `index`th) with its stats as `board` has them
/// (its type picked); none, no stats (as the list shows it, its type not picked); named `name` (its type and glow in
/// it), if given.
fn show_board_stats(
    fe: &mut FrontEnd,
    env: &mut FeEnv,
    index: usize,
    board: Option<&ssx_assets::career::store::StoreItem>,
    name: Option<String>,
) {
    let Some(mut u) = fe.equipment.shop.as_ref().and_then(|s| s.ui.get(index)).cloned() else { return };
    if let Some(n) = name {
        u.name = n;
    }
    if let Some(b) = board {
        for k in 0..3 {
            u.stats[k] = (b.stats[k].0, i64::from(b.stats[k].1));
        }
    }
    fill_entry(&mut fe.equipment.gear_info, env.loc, env.values, &u);
    // (the differences from what's equipped in its place: the rider's item in the same slot)
    let worn = fe
        .equipment
        .inv
        .as_ref()
        .and_then(|i| i.selected_gear.iter().skip(1).find(|g| g.slot == u.slot && !g.has(flag::EMPTY)).cloned());
    crate::render::set_compared_stat_numbers(worn.map(|g| shown_stats(&g)).unwrap_or_default());
    fe.publish.push("dp_selected_gear_info".into());
}

/// A board's drop-down's own rows: Type (if it has types), Perk and Glow (each what's picked), and Purchase (what it
/// comes to); `cursor` the row highlighted.
fn form_menu(index: usize, form: BoardForm, cursor: usize, env: &mut FeEnv) -> PerkMenu {
    let chosen = form.perks.get(form.perk_at);
    let item = chosen.map(|p| p.1.clone()).or_else(|| form.types.get(form.type_at).map(|t| t.1.clone()));
    let mut labels: Vec<(String, String)> = Vec::new();
    if !form.types.is_empty() {
        let picked = form.types.get(form.type_at).map_or_else(|| "Choose".to_string(), |t| t.0.clone());
        labels.push(("Type".to_string(), picked));
    }
    labels.push((PERK_TITLE.to_string(), chosen.map_or_else(|| "None".to_string(), |p| p.0.clone())));
    labels.push(("Glow".to_string(), board_glow_label(form.glow)));
    labels.push(("Purchase".to_string(), env.loc.currency(item.as_ref().map_or(0, |i| i.cost), true)));
    let items = item.map(|i| vec![i; labels.len()]).unwrap_or_default();
    let cursor = cursor.min(labels.len().saturating_sub(1));
    PerkMenu {
        index,
        items,
        labels,
        cursor,
        title: "Board".into(),
        step: String::new(),
        types: false,
        back: None,
        part: FormPart::Form,
        form: Some(Box::new(form)),
        wheel: None,
        focus: 0,
        suit: None,
        none: None,
    }
}

/// A board's Glow row's value: its colour's swatch, or one crossed out with none picked.
fn board_glow_label(glow: Option<(f32, f32, f32)>) -> String {
    glow.map_or_else(|| NO_GLOW.to_string(), |g| format!("{SWATCH}{}", ssx_core::board_glow::hex(glow_of(g))))
}

/// A perk's text, for the drop-down: one line, its markup (if any) out.
fn perk_label(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut tag = false;
    for c in text.chars() {
        match c {
            '<' => tag = true,
            '>' if tag => tag = false,
            _ if tag => {}
            '\r' | '\n' | '\t' => out.push(' '),
            _ => out.push(c),
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Y in a glow's colour window or a perks' list (or on a Glow or Perk row), as a row chosen: none (it's in the
/// drop-down's guide, not one of its rows).
const NONE_ROW: usize = usize::MAX;

/// Whether Y in a drop-down, where the keys are, is none (`NONE_ROW`).
fn takes_none(m: &PerkMenu) -> bool {
    matches!(m.part, FormPart::Palette | FormPart::SuitGlow)
        || m.title == PERK_TITLE
        || (matches!(m.part, FormPart::Form | FormPart::Suit)
            && m.labels.get(m.cursor).is_some_and(|l| l.0 == PERK_TITLE || l.0 == "Glow"))
}

/// Whether a drop-down is shown at the right of the rows it's from (a colour window, a custom suit's perks' list, a
/// board's types or perks).
fn is_window(m: &PerkMenu) -> bool {
    m.wheel.is_some() || matches!(m.part, FormPart::SuitPerks | FormPart::Types | FormPart::Perks)
}

/// The colour window shown beside a custom suit's rows while the keys are on them: the highlighted swatch's (or the
/// glow's); none on Perk or Purchase, or until a swatch is chosen. (Its perks' list is up only with the keys in it.)
fn window_beside(m: &PerkMenu) -> Option<PerkMenu> {
    let f = m.suit.as_ref().filter(|f| m.part == FormPart::Suit && f.palette)?;
    let part = match f.rows.get(m.cursor) {
        Some((p, parts)) => Some((*p, row_part(parts, m.focus))),
        None if m.cursor == f.rows.len() => None,
        None => return None,
    };
    let mut w = suit_wheel_of(m.index, (**f).clone(), part);
    w.focus = NO_FOCUS;
    Some(w)
}

/// The rows a window was opened from, shown beside it: a colour window's colour in them as it's picked.
fn rows_beside(m: &PerkMenu) -> Option<PerkMenu> {
    let mut rows = (**m.back.as_ref().filter(|_| is_window(m))?).clone();
    if let Some(look) = suit_look_shown(m) {
        let pieces = rows.suit.as_ref().map(|f| f.rows.clone()).unwrap_or_default();
        for (l, (p, parts)) in rows.labels.iter_mut().zip(&pieces) {
            *l = suit_row_label(&look, *p, parts);
        }
        if let Some(l) = rows.labels.get_mut(pieces.len()) {
            l.1 = suit_glow_label(&look);
        }
    } else if m.part == FormPart::Palette
        && let Some(l) = rows.labels.iter_mut().find(|l| l.0 == "Glow")
    {
        l.1 = board_glow_label(wheel_shown(m));
    }
    Some(rows)
}

/// A custom suit's look as its drop-down shows it (the colour highlighted, the wheel's as it moves).
fn suit_look_shown(m: &PerkMenu) -> Option<ssx_core::custom_suits::Look> {
    let f = m.suit.as_ref()?;
    let mut look = f.look.clone();
    match (m.part, wheel_shown(m)) {
        (FormPart::SuitChoice, _) => return None,
        (FormPart::SuitWheel(p, r), Some((h, s, b))) => {
            if let Some(finish) = finish_focused(m.focus).filter(|_| ssx_core::custom_suits::has_finish(p)) {
                set_part_finish(&mut look, p, r, finish);
            }
            set_part_colour(&mut look, p, r, Some(ssx_core::board_glow::from_hsv(h, s, b)));
        }
        (FormPart::SuitGlow, Some((h, s, _))) => look.glow = Some(ssx_core::board_glow::from_hsv(h, s, 1.0)),
        _ => {}
    }
    Some(look)
}

/// A drop-down as the drawing has it; `front`: the keys in it (else dimmed).
fn perk_box(m: &PerkMenu, front: bool) -> crate::render::PerkBox {
    // (the colour wheel's rows lit only while the keys are on them, not on the wheel or the slider)
    let cursor = if m.wheel.is_some() && m.focus != 2 { usize::MAX } else { m.cursor };
    let mut labels = m.labels.clone();
    // (a custom suit's highlighted piece: the swatch the keys are on marked, its only one too)
    if m.part == FormPart::Suit
        && let Some(l) = labels.get_mut(m.cursor)
        && l.1.contains(SWATCH)
    {
        let mut k = 0;
        l.1 =
            l.1.chars()
                .map(|c| {
                    if c != SWATCH {
                        return c;
                    }
                    k += 1;
                    if k - 1 == usize::from(m.focus) { '\u{2}' } else { c }
                })
                .collect();
    }
    crate::render::PerkBox {
        item: m.index,
        title: m.title.clone(),
        step: m.step.clone(),
        rows: labels,
        cursor,
        // (what the buttons do where the keys are, along the drop-down's foot; and the most this drop-down ever says:
        // its guide laid out for that, so nothing moves as the keys do)
        hints: perk_hints(m),
        hints_most: perk_hints_most(m),
        front,
        suit: m.suit.is_some(),
        // (a board's rows: its types and perks, the windows opened at its right)
        opens: m
            .form
            .as_ref()
            .filter(|_| m.part == FormPart::Form)
            .map(|f| f.types.iter().chain(&f.perks).map(|c| c.0.clone()).collect())
            .unwrap_or_default(),
    }
}

/// The drop-down told to the drawing (or that there's none), as it is now.
fn sync_perk_menu(fe: &FrontEnd) {
    let open = fe.equipment.shop.as_ref().filter(|_| shop_window_open(fe)).and_then(|s| s.perk_menu.as_ref());
    // (a window and the rows it's from, side by side, whichever the keys are in)
    let beside = open.and_then(|m| if is_window(m) { rows_beside(m) } else { window_beside(m) });
    let window = open.filter(|m| is_window(m)).or(beside.as_ref().filter(|m| is_window(m)));
    let rows = open.filter(|m| !is_window(m)).or(beside.as_ref().filter(|m| !is_window(m)));
    let shown = |m: &PerkMenu| perk_box(m, open.is_some_and(|o| std::ptr::eq(o, m)));
    crate::render::set_perk_menu([rows.map(shown), window.map(shown)], open.is_some_and(is_window));
    // (a custom suit being made kept as it is (`SUIT_DRAFT`))
    if let Some(m) = fe.equipment.shop.as_ref().and_then(|s| s.perk_menu.as_ref()).filter(|m| m.part == FormPart::Suit)
        && let Some(f) = m.suit.as_ref().filter(|f| f.look.picture.is_none())
        && let Ok(mut d) = SUIT_DRAFT.lock()
    {
        let begun = f.look != ssx_core::custom_suits::Look::default();
        *d = begun.then(|| (fe.equipment.rider_name(fe), f.look.clone()));
    }
    crate::render::set_colour_wheel(window.and_then(|m| m.wheel.map(|(h, s, b)| (h, s, b, m.focus))));
    // (a piece's colour as it was when its wheel opened, beside the one picked)
    let was = fe
        .equipment
        .shop
        .as_ref()
        .and_then(|s| s.perk_menu.as_ref())
        .filter(|m| matches!(m.part, FormPart::SuitWheel(..)))
        .and_then(|m| m.suit.as_ref()?.wheel_start.filter(|&w| m.wheel != Some(w)));
    crate::render::set_colour_was(was.map(|(h, s, b)| ssx_core::board_glow::from_hsv(h, s, b)));
    // (a piece's colour's wheel: its finish's sliders (its gloss, -1 glossy to 1 matte; its metal, 0 to 1))
    let finish = window.and_then(|m| match (m.part, m.suit.as_ref()) {
        (FormPart::SuitWheel(p, r), Some(f)) if ssx_core::custom_suits::has_finish(p) => {
            let (g, mt) = finish_focused(m.focus).unwrap_or_else(|| part_finish(&f.look, p, r));
            Some((f32::from(g) / 100.0, f32::from(mt) / 100.0))
        }
        _ => None,
    });
    crate::render::set_finish_sliders(finish);
    // (a board's glow as it's picked (the wheel's as it moves), shown on the 3-D rider's board)
    let glow =
        fe.equipment.shop.as_ref().filter(|_| shop_window_open(fe)).and_then(|s| s.perk_menu.as_ref()).and_then(|m| {
            if m.part == FormPart::Palette { wheel_shown(m) } else { m.form.as_ref().and_then(|f| f.glow) }
        });
    ssx_core::board_glow::set_preview(glow.map(glow_of));
    // (a suit's perk: the one highlighted in its list, else the one picked, its big head or hands shown on the 3-D rider)
    let big = open.and_then(|m| m.items.get(m.cursor)).filter(|i| i.kind == 0).map(|i| {
        let is = |perk: i8| i.stats.iter().any(|s| s.0 == i64::from(perk));
        let both = is(showcase::STAT_BIG_HEAD_AND_HANDS);
        (both || is(showcase::STAT_BIG_HEAD), both || is(showcase::STAT_BIG_HANDS))
    });
    ssx_core::rider_showcase::set_big_preview(big);
    // (a custom suit's look as it's picked (the colour highlighted in a piece's list, the wheel's as it moves), shown
    // on the 3-D rider meanwhile)
    let look = open.and_then(suit_look_shown);
    ssx_core::custom_suits::set_preview(look);
    // (a suit's rows: the part the highlighted swatch colours pulsed white on the 3-D rider; not on its wheel, its
    // colour to be seen: only the one pulse as it's come to from another's (`suit_wheel_step`), until it's changed)
    let flash =
        fe.equipment.shop.as_ref().filter(|_| shop_window_open(fe)).and_then(|s| s.perk_menu.as_ref()).and_then(|m| {
            if let FormPart::SuitWheel(p, r) = m.part {
                let as_opened =
                    m.suit.as_ref().is_some_and(|f| f.wheel_start == m.wheel) && swatch_focused(m.focus).is_none();
                return ssx_core::custom_suits::flash().filter(|f| as_opened && f.1 && f.0 == flash_parts(p, r));
            }
            if m.part != FormPart::Suit {
                return None;
            }
            let (p, parts) = m.suit.as_ref()?.rows.get(m.cursor)?;
            Some((flash_parts(*p, row_part(parts, m.focus)), false))
        });
    ssx_core::custom_suits::set_flash(flash);
}

/// The parts a swatch's colour goes on (its own, and any coloured with it), to pulse.
fn flash_parts(piece: usize, part: usize) -> Vec<(usize, usize)> {
    ssx_core::custom_suits::linked(&ssx_core::custom_suits::regions_rider(), piece, part)
}

/// A drop-down's button hints: what A, B and the rest do where the keys are in it (each the controller's buttons'
/// pictures and a word). As many wherever the keys are in a wheel: its box the same size.
fn perk_hints(m: &PerkMenu) -> Vec<crate::render::PerkHint> {
    use crate::render::HintIcon::{A, B, Dpad, DpadAcross, Lb, Rb, X, Y};
    if m.wheel.is_some() {
        let piece = matches!(m.part, FormPart::SuitWheel(..));
        let (first, a): (crate::render::PerkHint, &str) = match m.focus {
            WHEEL_ACTIVE => ((&[Dpad], "Color"), "Next"),
            0 => ((&[Dpad], "Move"), "Color"),
            1 | GLOSS_FOCUS | METAL_FOCUS => ((&[DpadAcross], "Adjust"), "Next"),
            f if is_recent(f) => ((&[DpadAcross], "Pick"), "Use"),
            _ => ((&[Dpad], "Move"), "Select"),
        };
        return if piece {
            vec![first, (&[A], a), (&[Lb, Rb], "Part"), (&[X], "Done"), (&[Y], "Reset"), (&[B], "Back")]
        } else {
            vec![first, (&[A], a), (&[X], "Done"), (&[Y], "None"), (&[B], "Back")]
        };
    }
    if m.part == FormPart::Suit {
        let pieces = m.suit.as_ref().map_or(0, |f| f.rows.len());
        return match m.cursor {
            c if c < pieces => vec![(&[DpadAcross], "Part"), (&[A], "Edit"), (&[Y], "Reset"), (&[B], "Back")],
            c if c == pieces => vec![(&[A], "Edit"), (&[Y], "None"), (&[B], "Back")],
            _ if takes_none(m) => vec![(&[A], "Select"), (&[Y], "None"), (&[B], "Back")],
            _ => vec![(&[A], "Select"), (&[B], "Back")],
        };
    }
    if takes_none(m) {
        return vec![(&[A], "Select"), (&[Y], "None"), (&[B], "Back")];
    }
    vec![(&[A], "Select"), (&[B], "Back")]
}

/// The widest button hints a drop-down has, wherever the keys are in it.
fn perk_hints_most(m: &PerkMenu) -> Vec<crate::render::PerkHint> {
    use crate::render::HintIcon::{A, B, DpadAcross, Y};
    if m.part == FormPart::Suit {
        return vec![(&[DpadAcross], "Part"), (&[A], "Edit"), (&[Y], "Reset"), (&[B], "Back")];
    }
    if m.part == FormPart::Form {
        return vec![(&[A], "Select"), (&[Y], "None"), (&[B], "Back")];
    }
    let mut hints = perk_hints(m);
    if m.wheel.is_some() {
        hints[0] = (&[DpadAcross], "Adjust");
        hints[1] = (&[A], "Select");
    }
    hints
}

/// The colour a wheel's drop-down shows (on the 3-D rider): one of the recent colours, while it's highlighted; else the
/// wheel's (its hue, saturation and brightness; a glow's always full).
fn wheel_shown(m: &PerkMenu) -> Option<(f32, f32, f32)> {
    let slider = matches!(m.part, FormPart::SuitWheel(..));
    let recent = swatch_focused(m.focus);
    let (h, s, b) = match recent {
        Some(c) => ssx_core::custom_suits::to_hsv(c),
        None => m.wheel?,
    };
    Some((h, s, if slider { b } else { 1.0 }))
}

/// A recent colour under the mouse (`i`th): highlighted (shown on the 3-D rider); clicked (`take`), the wheel at it.
pub fn perk_menu_recent(fe: &mut FrontEnd, i: usize, take: bool) {
    let Some(&c) = ssx_core::board_glow::recent().get(i) else { return };
    let mut changed = false;
    if let Some(menu) = fe.equipment.shop.as_mut().and_then(|s| s.perk_menu.as_mut()).filter(|m| m.wheel.is_some()) {
        let slider = matches!(menu.part, FormPart::SuitWheel(..));
        let f = 3 + i.min(250) as u8;
        if take {
            let (h, s, v) = ssx_core::custom_suits::to_hsv(c);
            menu.wheel = Some((h, s, if slider { v } else { 1.0 }));
            if let Some(finish) = ssx_core::board_glow::recent_finish(i)
                && let FormPart::SuitWheel(p, r) = menu.part
                && ssx_core::custom_suits::has_finish(p)
                && let Some(form) = menu.suit.as_mut()
            {
                set_part_finish(&mut form.look, p, r, finish);
            }
            menu.focus = if slider { 1 } else { 2 };
            menu.cursor = 0;
            changed = true;
        } else if menu.focus != f {
            menu.focus = f;
            changed = true;
        }
    }
    if changed {
        if take {
            fe.play_sound(2);
        } else {
            fe.play_sound(0);
        }
        sync_perk_menu(fe);
    }
}

/// The glow's colour wheel: its colour picked (the mouse on it): its hue and saturation.
pub fn perk_menu_colour(fe: &mut FrontEnd, hue: f32, sat: f32) {
    let mut moved = false;
    if let Some(wheel) = fe.equipment.shop.as_mut().and_then(|s| s.perk_menu.as_mut()).and_then(|m| m.wheel.as_mut()) {
        let to = (hue.rem_euclid(1.0), sat.clamp(0.0, 1.0), wheel.2);
        moved = *wheel != to;
        *wheel = to;
    }
    if let Some(menu) = fe.equipment.shop.as_mut().and_then(|s| s.perk_menu.as_mut()).filter(|m| m.focus != 0) {
        menu.focus = 0;
        moved = true;
    }
    if moved {
        sync_perk_menu(fe);
    }
}

/// The glow's brightness picked (the mouse on its slider): 0 its dim end, 1 its bright end.
pub fn perk_menu_brightness(fe: &mut FrontEnd, at: f32) {
    let mut moved = false;
    if let Some(wheel) = fe.equipment.shop.as_mut().and_then(|s| s.perk_menu.as_mut()).and_then(|m| m.wheel.as_mut()) {
        let to = at.clamp(0.0, 1.0);
        moved = wheel.2 != to;
        wheel.2 = to;
    }
    if let Some(menu) = fe.equipment.shop.as_mut().and_then(|s| s.perk_menu.as_mut()).filter(|m| m.focus != 1) {
        menu.focus = 1;
        moved = true;
    }
    if moved {
        sync_perk_menu(fe);
    }
}

/// A piece's colour's wheel's finish's slider (`which`: `GLOSS_FOCUS`, `METAL_FOCUS`) under the mouse at `at` (0 to 1
/// across it): its gloss (glossy at its left, matte at its right) or metal set so.
pub fn perk_menu_finish(fe: &mut FrontEnd, which: u8, at: f32) {
    let mut moved = false;
    if let Some(menu) = fe.equipment.shop.as_mut().and_then(|s| s.perk_menu.as_mut())
        && let FormPart::SuitWheel(p, r) = menu.part
        && ssx_core::custom_suits::has_finish(p)
        && let Some(f) = menu.suit.as_mut()
    {
        let at = at.clamp(0.0, 1.0);
        let (g, m) = part_finish(&f.look, p, r);
        let to = if which == GLOSS_FOCUS {
            // (normal at its left, glossy to its right)
            (-(at * 100.0).round() as i8, m)
        } else {
            (g, (at * 100.0).round() as u8)
        };
        if to != (g, m) {
            set_part_finish(&mut f.look, p, r, to);
            moved = true;
        }
        if menu.focus != which {
            menu.focus = which;
            moved = true;
        }
    }
    if moved {
        sync_perk_menu(fe);
    }
}

/// The mouse over none of a colour wheel's drop-down's rows, recent colours, wheel or sliders: whichever was
/// highlighted no longer is (the 3-D rider back in the wheel's colour, as Confirm shows it); the wheel chosen (the keys
/// moving its mark) stays so.
pub fn perk_menu_unhover(fe: &mut FrontEnd) {
    let mut moved = false;
    if let Some(menu) = fe.equipment.shop.as_mut().and_then(|s| s.perk_menu.as_mut()).filter(|m| m.wheel.is_some())
        && (menu.focus == 2 || is_recent(menu.focus) || matches!(menu.focus, 0 | 1 | GLOSS_FOCUS | METAL_FOCUS))
    {
        menu.focus = NO_FOCUS;
        moved = true;
    }
    if moved {
        sync_perk_menu(fe);
    }
}

/// A colour wheel's mark (its hue and saturation) moved by `dx` across and `dy` down (the wheel's edge 1 out from its
/// middle), kept on the wheel (past its edge: at its edge, along it).
fn wheel_moved(hue: f32, sat: f32, dx: f32, dy: f32) -> (f32, f32) {
    let t = hue * std::f32::consts::TAU;
    let (x, y) = (t.cos() * sat + dx, t.sin() * sat + dy);
    let len = (x * x + y * y).sqrt();
    let (x, y) = if len > 1.0 { (x / len, y / len) } else { (x, y) };
    let sat = (x * x + y * y).sqrt().min(1.0);
    let hue = if sat > 0.001 { (y.atan2(x) / std::f32::consts::TAU).rem_euclid(1.0) } else { hue };
    (hue, sat)
}

/// Whether a colour wheel's mark is chosen (A on the wheel): held directions glide it any way (`perk_wheel_glide`).
pub fn perk_wheel_active(fe: &FrontEnd) -> bool {
    perk_menu_wheel(fe)
        && fe.equipment.shop.as_ref().and_then(|s| s.perk_menu.as_ref()).is_some_and(|m| m.focus == WHEEL_ACTIVE)
}

/// A chosen colour wheel's mark glided by `dx` across and `dy` down (the wheel's edge 1 out from its middle): the
/// left stick's tilt, the D-pad's and the arrows' held directions together (diagonals too), each frame.
pub fn perk_wheel_glide(fe: &mut FrontEnd, dx: f32, dy: f32) {
    if !perk_wheel_active(fe) || (dx == 0.0 && dy == 0.0) {
        return;
    }
    let menu = fe.equipment.shop.as_mut().and_then(|s| s.perk_menu.as_mut());
    let Some((hue, sat, _)) = menu.and_then(|m| m.wheel.as_mut()) else { return };
    (*hue, *sat) = wheel_moved(*hue, *sat, dx, dy);
    sync_perk_menu(fe);
}

/// Whether a held direction glides (repeats fast, a small step at a time) in a colour wheel's drop-down: a slider's
/// handle left and right; else (between its parts, its rows, its recent colours) it steps as a list does. (The chosen
/// wheel's mark glides on its own: `perk_wheel_glide`.)
pub fn perk_menu_glides(fe: &FrontEnd, b: crate::game::input::Button) -> bool {
    use crate::game::input::Button;
    let Some(m) = fe.equipment.shop.as_ref().and_then(|s| s.perk_menu.as_ref()).filter(|m| m.wheel.is_some()) else {
        return false;
    };
    let across = matches!(b, Button::DpadLeft | Button::DpadRight);
    across && matches!(m.focus, 1 | GLOSS_FOCUS | METAL_FOCUS)
}

/// Whether the drop-down is the glow's colour wheel.
pub fn perk_menu_wheel(fe: &FrontEnd) -> bool {
    perk_menu_open(fe)
        && fe.equipment.shop.as_ref().and_then(|s| s.perk_menu.as_ref()).is_some_and(|m| m.wheel.is_some())
}

/// Whether the keys are in a window at the right of the rows it's from (`is_window`).
pub fn perk_menu_window(fe: &FrontEnd) -> bool {
    perk_menu_open(fe) && fe.equipment.shop.as_ref().and_then(|s| s.perk_menu.as_ref()).is_some_and(is_window)
}

/// Whether the shop's perks are dropped down.
pub fn perk_menu_open(fe: &FrontEnd) -> bool {
    shop_window_open(fe) && fe.equipment.shop.as_ref().is_some_and(|s| s.perk_menu.is_some())
}

/// The drop-down shut (B, a click off it): the list as it was, nothing bought.
pub fn perk_menu_shut(fe: &mut FrontEnd, sound: bool) {
    let Some(menu) = fe.equipment.shop.as_mut().and_then(|s| s.perk_menu.take()) else { return };
    if sound {
        fe.play_sound(4);
    }
    crate::render::clear_perk_menu();
    crate::render::set_colour_wheel(None);
    ssx_core::board_glow::set_preview(None);
    ssx_core::custom_suits::set_preview(None);
    crate::render::gear_goto(menu.index);
}

/// B in the drop-down: a board's perks back to its types; else shut.
pub fn perk_menu_back(fe: &mut FrontEnd) {
    // (a window up beside a custom suit's rows: that shut first)
    if let Some(m) = fe.equipment.shop.as_mut().and_then(|s| s.perk_menu.as_mut())
        && window_beside(m).is_some()
        && let Some(f) = m.suit.as_mut()
    {
        f.palette = false;
        fe.play_sound(4);
        sync_perk_menu(fe);
        return;
    }
    let back = fe.equipment.shop.as_mut().and_then(|s| s.perk_menu.as_mut()).and_then(|m| {
        let back = m.back.take()?;
        // (out of a custom suit's rows: what to make, the suit as it is now kept to go on with)
        match (m.part, back.part, m.suit.as_ref()) {
            (FormPart::Suit, FormPart::SuitChoice, Some(f)) => Some(Box::new(suit_choice_menu(m.index, (**f).clone()))),
            _ => Some(back),
        }
    });
    match back {
        Some(prev) => {
            if let Some(shop) = fe.equipment.shop.as_mut() {
                shop.perk_menu = Some(*prev);
            }
            fe.play_sound(4);
            sync_perk_menu(fe);
        }
        None => perk_menu_shut(fe, true),
    }
}

/// The mouse over a colour wheel's drop-down's wheel (0), its brightness slider (1) or a finish's (`GLOSS_FOCUS`,
/// `METAL_FOCUS`): highlighted (not while the wheel's chosen: the keys moving its mark).
pub fn perk_menu_hover_control(fe: &mut FrontEnd, which: u8) {
    let mut moved = false;
    if let Some(menu) = fe.equipment.shop.as_mut().and_then(|s| s.perk_menu.as_mut()).filter(|m| m.wheel.is_some())
        // (the wheel chosen: pointing at it changes nothing, at a slider goes to that)
        && !(menu.focus == WHEEL_ACTIVE && which == 0)
        && menu.focus != which
    {
        menu.focus = which;
        moved = true;
    }
    if moved {
        fe.play_sound(0);
        sync_perk_menu(fe);
    }
}

/// The mouse over a row of the drop-down: highlighted.
pub fn perk_menu_hover(fe: &mut FrontEnd, row: usize) {
    let mut moved = false;
    if let Some(menu) = fe.equipment.shop.as_mut().and_then(|s| s.perk_menu.as_mut()).filter(|m| row < m.items.len()) {
        moved = menu.cursor != row || (menu.wheel.is_some() && menu.focus != 2);
        menu.cursor = row;
        // (a custom suit's rows: their swatch the keys are on kept (the mouse moves it by pointing at a swatch))
        if menu.part != FormPart::Suit {
            menu.focus = 2;
        }
    }
    if moved {
        crate::render::perk_highlight_snap();
        fe.play_sound(0);
        sync_perk_menu(fe);
    }
}

/// A custom suit's piece's swatch under the mouse (its row, its place in it): highlighted; clicked (`take`), its
/// colour's wheel opened.
pub fn perk_menu_swatch(fe: &mut FrontEnd, row: usize, part: usize, take: bool) {
    let mut moved = false;
    if let Some(menu) = fe
        .equipment
        .shop
        .as_mut()
        .and_then(|s| s.perk_menu.as_mut())
        .filter(|m| m.part == FormPart::Suit && row < m.items.len())
    {
        let f = part.min(usize::from(u8::MAX)) as u8;
        moved = menu.cursor != row || menu.focus != f;
        menu.cursor = row;
        menu.focus = f;
    }
    if take {
        perk_menu_choose(fe, row);
    } else if moved {
        crate::render::perk_highlight_snap();
        fe.play_sound(0);
        sync_perk_menu(fe);
    }
}

/// The mouse's wheel over the drop-down: its highlight a row up (or down), not round.
pub fn perk_menu_step(fe: &mut FrontEnd, down: bool) {
    let mut moved = false;
    if let Some(menu) = fe.equipment.shop.as_mut().and_then(|s| s.perk_menu.as_mut()) {
        let to = if down {
            (menu.cursor + 1).min(menu.items.len().saturating_sub(1))
        } else {
            menu.cursor.saturating_sub(1)
        };
        moved = to != menu.cursor;
        menu.cursor = to;
    }
    if moved {
        crate::render::perk_highlight_snap();
        fe.play_sound(0);
        sync_perk_menu(fe);
    }
}

/// The mouse pressed on the window beside a custom suit's rows (or right to it): the keys in it.
pub fn perk_window_enter(fe: &mut FrontEnd) {
    let Some(menu) = fe.equipment.shop.as_mut().and_then(|s| s.perk_menu.as_mut()) else { return };
    let Some(mut window) = window_beside(menu) else { return };
    window.focus = 0;
    window.back = Some(Box::new(menu.clone()));
    *menu = window;
    sync_perk_menu(fe);
}

/// A click on a row beside a colour window or perks' list (and its swatch, if on one; none: left for the rows as they are): the
/// window's colour kept, on to that (next update).
pub fn perk_menu_beside(fe: &mut FrontEnd, to: Option<(usize, Option<usize>)>) {
    if !fe.equipment.shop_presses.iter().any(|p| matches!(p, ShopPress::Perk(_) | ShopPress::Beside(..))) {
        fe.play_sound(2);
        fe.equipment.shop_presses.push(ShopPress::Beside(to));
    }
}

/// A row of the drop-down chosen (A, or a click on it; next update).
pub fn perk_menu_choose(fe: &mut FrontEnd, row: usize) {
    if fe
        .equipment
        .shop
        .as_ref()
        .and_then(|s| s.perk_menu.as_ref())
        .is_some_and(|m| row < m.items.len() || (row == NONE_ROW && takes_none(m)))
        && !fe.equipment.shop_presses.iter().any(|p| matches!(p, ShopPress::Perk(_)))
    {
        // (the last drop-down's Back: as B)
        if row > 0
            && fe.equipment.shop.as_ref().and_then(|s| s.perk_menu.as_ref()).is_some_and(|m| m.part == FormPart::Buy)
        {
            perk_menu_back(fe);
            return;
        }
        fe.play_sound(2);
        fe.equipment.shop_presses.push(ShopPress::Perk(row));
    }
}

/// B in the shop's window: the perks' drop-down shut; from a list, back to the kinds' buttons; from them, the shop
/// shut.
pub(super) fn shop_back(fe: &mut FrontEnd, env: &mut FeEnv) {
    let whole = std::mem::take(&mut fe.equipment.shop_shut_whole);
    let Some(shop) = fe.equipment.shop.as_mut() else { return };
    if shop.perk_menu.is_some() {
        perk_menu_back(fe);
    } else if !shop.on_buttons
        && let Some((at, _)) = shop.suit_top.take()
    {
        // (a suit's pants: back to its jackets, the one picked highlighted)
        fe.play_sound(4);
        shop_fill(fe, env, 0);
        let n = fe.equipment.shop.as_ref().map_or(0, |s| s.ui.len());
        if n > 0 {
            crate::render::gear_goto(at.min(n - 1));
        }
    } else if !shop.on_buttons && !whole {
        shop.on_buttons = true;
        shop.button = shop.kind;
        fe.play_sound(4);
    } else {
        shop_close(fe, env);
    }
}

/// An item of the shop's chosen (A on it): what there is to pick for it dropped down, then Purchase and Back; a mod
/// bought at once.
pub(super) fn shop_buy(fe: &mut FrontEnd, env: &mut FeEnv, index: usize) {
    let kind = fe.equipment.shop.as_ref().map_or(-1, |s| s.kind);
    // (the "+" tile: a PNG asked for (a file picker, in the player's own boards' folder); the picture picked, its
    // board is in the shop, listed first and highlighted, to buy like any other)
    if kind == 1 && index == 0 && fe.equipment.shop.as_ref().is_some_and(|s| s.perk_menu.is_none()) {
        let opened = ssx_core::custom_boards::pick_picture();
        fe.note(format!(
            "equipment: the shop: a custom board's picture asked for ({}, {:?})",
            if opened { "the picker opened" } else { "the picker not opened" },
            ssx_core::custom_boards::dir()
        ));
        if opened {
            fe.play_sound(2);
        }
        return;
    }
    // (the suits' "+" tile: what to make asked (a custom suit, or one imported); one of the player's own suits
    // (after it): its drop-down opened)
    if kind == 0
        && let Some(shop) = fe.equipment.shop.as_ref()
        && shop.perk_menu.is_none()
        && shop.suit_top.is_none()
        && shop.suit_plus
    {
        if index == 0 {
            suit_choose(fe, env, index);
            return;
        }
        if let Some(file) = shop.custom_suits.get(index - 1).cloned() {
            let look = ssx_core::custom_suits::Look { picture: Some(file), ..Default::default() };
            suit_open(fe, env, index, look);
            return;
        }
    }
    if matches!(kind, 0..=2) {
        // (already down: A chooses in it (the screen's own A shouldn't get here, but if it does, not a second))
        if fe.equipment.shop.as_ref().is_some_and(|s| s.perk_menu.is_some()) {
            return;
        }
        // (a suit's jacket: its pants listed next)
        if kind == 0
            && let Some(shop) = fe.equipment.shop.as_mut()
            && shop.suit_top.is_none()
            && let Some(top) = shop.items.get(index).map(|s| s.descriptions[0])
        {
            shop.suit_top = Some((index, top));
            fe.play_sound(2);
            fe.note(format!("equipment: the shop: jacket {index} picked, its pants listed"));
            shop_fill(fe, env, 0);
            return;
        }
        if shop_pick_perk(fe, env, index) {
            return;
        }
    }
    // (nothing to pick: straight to Purchase or Back)
    if fe.equipment.shop.as_ref().is_some_and(|s| s.perk_menu.is_some()) {
        return;
    }
    let Some(item) = fe.equipment.shop.as_ref().and_then(|s| s.items.get(index)).cloned() else { return };
    fe.play_sound(2);
    // (a mod: bought at once)
    if kind == 3 {
        crate::render::gear_goto(index);
        shop_purchase_named(fe, env, item, None, None, None, None);
        return;
    }
    open_buy(fe, env, index, item, None);
}

/// The "+" tile's name in the boards' list, and its picture's (made with the HD icons, `BakedIcons\<name>.png`).
const PLUS_NAME: &str = "Import Board";
const PLUS_ICON: &str = "port_add_board";
/// The "+" tile's name in the suits' list (its picture the boards' "+" tile's).
const SUIT_PLUS_NAME: &str = "Custom Suit";
/// The custom boards' pictures last seen in the folder, and when it was last looked at.
static CUSTOM_SEEN: std::sync::Mutex<Option<(Vec<String>, std::time::Instant)>> = std::sync::Mutex::new(None);

/// The player's own boards kept to their folder: the picture picked by the "+" tile's file picker listed (first,
/// after the "+") and its board highlighted, to be bought or not; and, the folder looked at once a second, a picture
/// added or taken out of it shown in the shop's boards list, a bought board whose picture's gone taken out of the
/// inventory.
fn custom_board_watch(fe: &mut FrontEnd, env: &mut FeEnv) {
    let boards_shown = |fe: &FrontEnd| {
        fe.equipment.shop.as_ref().is_some_and(|s| s.kind == 1 && !s.on_buttons && s.perk_menu.is_none())
            && shop_window_open(fe)
    };
    if let Some(picked) = ssx_core::custom_boards::take_picked() {
        match picked {
            Some(file) if boards_shown(fe) => {
                fe.note(format!("equipment: the shop: a custom board's picture {file:?} picked"));
                shop_fill(fe, env, 1);
                if let Some(at) =
                    fe.equipment.shop.as_ref().and_then(|s| s.custom.iter().position(|f| *f == file)).map(|i| i + 1)
                {
                    // (the new board highlighted, not the "+", and kept so through the list's filling)
                    fe.equipment.hovered = Some((List::Items, at));
                    crate::render::gear_hold(at);
                    fe.play_sound(2);
                }
            }
            Some(file) => fe.note(format!("equipment: the shop: {file:?} picked, the boards' list no longer shown")),
            None => fe.note("equipment: the shop: no custom board's picture picked"),
        }
    }
    let changed = {
        let Ok(mut w) = CUSTOM_SEEN.lock() else { return };
        let now_wanted = ssx_core::custom_boards::take_changed();
        if !now_wanted && w.as_ref().is_some_and(|w| w.1.elapsed().as_secs_f32() < 1.0) {
            return;
        }
        let now = ssx_core::custom_boards::list();
        let changed = w.as_ref().is_none_or(|w| w.0 != now);
        *w = Some((now, std::time::Instant::now()));
        changed
    };
    if !changed {
        return;
    }
    // (bought boards whose pictures are gone: out of the inventory, any rider on one back on their own board)
    let gone = ssx_core::custom_boards::take_missing();
    let had = fe.equipment.inv.is_some();
    let inv_now = (!gone.is_empty()).then(|| inv(fe));
    for &(key, src) in &gone {
        if src == 1 {
            fe.profile.generated.remove(&key);
        }
        ssx_core::board_glow::set(key, src, None);
        ssx_core::board_glow::set_name(key, src, None);
        let catalog = inv_now.as_ref().map(|i| &i.catalog);
        for (rider, stats) in fe.profile.riders.iter_mut() {
            if stats.last_board == (key, src) {
                let own = ssx_assets::career::profile::RiderStats::created_for(&fe.career, *rider, |k| {
                    catalog.is_some_and(|c| c.entries.contains_key(&k))
                });
                stats.last_board = own.last_board;
            }
        }
        fe.note(format!("equipment: a custom board's picture gone: {key:#010x}/{src} taken out of the inventory"));
    }
    if let Some(i) = inv_now {
        fe.equipment.inv = Some(i);
    }
    if !gone.is_empty() && had {
        set_category(fe, env, fe.equipment.category);
        publish_list(fe, "dp_inventory_items");
    }
    // (the shop's boards list shown again with the folder's pictures as they are now)
    if boards_shown(fe) {
        let at = fe.equipment.hovered.filter(|h| h.0 == List::Items).map(|h| h.1);
        shop_fill(fe, env, 1);
        if let Some(at) = at {
            let n = fe.equipment.shop.as_ref().map_or(0, |s| s.items.len());
            crate::render::gear_goto(at.min(n.saturating_sub(1)));
        }
    }
}

/// The Custom Event Menus mod: a custom suit's drop-down (its rows, `part`), the suit as picked so far with it.
#[allow(clippy::too_many_arguments)]
fn suit_perk_menu(
    index: usize,
    title: String,
    labels: Vec<(String, String)>,
    cursor: usize,
    part: FormPart,
    form: SuitForm,
    back: Option<Box<PerkMenu>>,
    wheel: Option<(f32, f32, f32)>,
) -> PerkMenu {
    let items = vec![form.chosen().clone(); labels.len()];
    let cursor = cursor.min(labels.len().saturating_sub(1));
    PerkMenu {
        index,
        items,
        labels,
        cursor,
        title,
        step: String::new(),
        types: false,
        back,
        part,
        form: None,
        wheel,
        // (a wheel: chosen as it opens, the keys moving its mark)
        focus: if wheel.is_some() { WHEEL_ACTIVE } else { 0 },
        suit: Some(Box::new(form)),
        none: None,
    }
}

/// A custom suit being made from the list's `index`th (the "+" tile, or one of the player's own suits after it): the
/// rider's default suit (the "+" tile's), named for its picture (or "Custom Suit"), in `look`.
fn suit_form(fe: &FrontEnd, env: &mut FeEnv, index: usize, look: ssx_core::custom_suits::Look) -> Option<SuitForm> {
    let shop = fe.equipment.shop.as_ref()?;
    let item = shop.items.first()?.clone();
    let glowing = shop.glow && shop.rarity == inventory::SHOP_LEGENDARY;
    let name = match &look.picture {
        Some(_) => shop.ui.get(index)?.name.clone(),
        None if glowing => "Custom Glowing Suit".to_string(),
        None => "Custom Suit".to_string(),
    };
    let perks = fe.equipment.inv.as_ref().map(|inv| form_perks(inv, fe, env, &item)).unwrap_or_default();
    let perk_more = perks_more(&perks, env.loc);
    Some(SuitForm {
        name,
        item,
        perks,
        perk_at: 0,
        palette: false,
        perk_more,
        look,
        rows: suit_rows(),
        wheel_start: None,
    })
}

/// The row to go on with the custom suit begun and left (B), over making a new one.
const SUIT_CONTINUE: &str = "Continue Suit";

/// The custom suit being made from the "+" tile, as it was last (its rider, its look): kept if it's left (B, or the
/// shop shut, or not enough credits for it) to go on with; gone once it's bought or a new one's begun.
static SUIT_DRAFT: std::sync::Mutex<Option<(String, ssx_core::custom_suits::Look)>> = std::sync::Mutex::new(None);

/// The suits' "+" tile's drop-down: what to make.
fn suit_choice_menu(index: usize, form: SuitForm) -> PerkMenu {
    // (one begun and left: to go on with first)
    let begun = form.look != ssx_core::custom_suits::Look::default();
    let labels = begun
        .then_some(SUIT_CONTINUE)
        .into_iter()
        .chain(["Create Suit", "Import Suit"])
        .map(|l| (l.to_string(), String::new()))
        .collect();
    suit_perk_menu(index, "Custom Suit".into(), labels, 0, FormPart::SuitChoice, form, None, None)
}

/// A custom suit's rows: each piece the 3-D rider has (in the shop's order), with the parts (colours) of its design
/// listed in its row (a jacket's green, its white pattern, its orange zip: a swatch each; not a part that's another
/// piece's (`custom_suits::LINKS`)); not known yet, a row for each whole piece.
fn suit_rows() -> Vec<(usize, Vec<usize>)> {
    use ssx_core::custom_suits as cs;
    let regions = cs::regions();
    let rider = cs::regions_rider();
    if regions.len() != cs::PIECES.len() || regions.iter().all(Vec::is_empty) {
        return cs::SHOWN_ORDER.iter().map(|&p| (p, Vec::new())).collect();
    }
    cs::SHOWN_ORDER
        .iter()
        .map(|&p| {
            (p, (0..regions[p].len().min(cs::REGIONS)).filter(|&k| !cs::is_linked(&rider, p, k)).collect::<Vec<_>>())
        })
        .filter(|(_, parts)| !parts.is_empty())
        .collect()
}

/// A part's colour as picked (a whole piece's: its first part's).
fn part_colour(look: &ssx_core::custom_suits::Look, piece: usize, part: usize) -> Option<[u8; 3]> {
    look.colours[piece][if part == ALL_PARTS { 0 } else { part }]
}

/// A part's colour picked (a whole piece's: every part of it), and every part coloured with it (another piece's).
fn set_part_colour(look: &mut ssx_core::custom_suits::Look, piece: usize, part: usize, colour: Option<[u8; 3]>) {
    if part == ALL_PARTS {
        look.colours[piece] = [colour; ssx_core::custom_suits::REGIONS];
        return;
    }
    for (p, r) in ssx_core::custom_suits::linked(&ssx_core::custom_suits::regions_rider(), piece, part) {
        if let Some(c) = look.colours[p].get_mut(r) {
            *c = colour;
        }
    }
}

/// A part's colour wheel's glow toggle's row (under Confirm).
const SUIT_GLOW_ROW: usize = 0;

/// A part's colour's wheel's Confirm row: under its glow's toggle, if it has one.
fn suit_confirm_row(piece: usize) -> usize {
    usize::from(ssx_core::custom_suits::can_glow(piece))
}

/// Whether a part is set to glow (a whole piece's: its first part).
fn part_glows(look: &ssx_core::custom_suits::Look, piece: usize, part: usize) -> bool {
    look.glows[piece][if part == ALL_PARTS { 0 } else { part }]
}

/// A part set to glow or not (a whole piece's: every part of it), and every part coloured with it.
fn set_part_glows(look: &mut ssx_core::custom_suits::Look, piece: usize, part: usize, on: bool) {
    if part == ALL_PARTS {
        look.glows[piece] = [on; ssx_core::custom_suits::REGIONS];
        return;
    }
    for (p, r) in ssx_core::custom_suits::linked(&ssx_core::custom_suits::regions_rider(), piece, part) {
        if let Some(g) = look.glows[p].get_mut(r) {
            *g = on;
        }
    }
}

/// A part's finish (gloss: -100 glossy to 100 matte; metal: 0 to 100) as picked (a whole piece's: its first part's).
fn part_finish(look: &ssx_core::custom_suits::Look, piece: usize, part: usize) -> (i8, u8) {
    look.finish[piece][if part == ALL_PARTS { 0 } else { part }]
}

/// A part's finish picked (a whole piece's: every part of it), and every part coloured with it.
fn set_part_finish(look: &mut ssx_core::custom_suits::Look, piece: usize, part: usize, finish: (i8, u8)) {
    if part == ALL_PARTS {
        look.finish[piece] = [finish; ssx_core::custom_suits::REGIONS];
        return;
    }
    for (p, r) in ssx_core::custom_suits::linked(&ssx_core::custom_suits::regions_rider(), piece, part) {
        if let Some(f) = look.finish[p].get_mut(r) {
            *f = finish;
        }
    }
}

/// Where a colour's wheel starts, the part's own colour not known: a blue.
const WHEEL_UNKNOWN: (f32, f32, f32) = (0.6, 0.75, 0.8);

/// A part back as the suit has it: its own colour and finish, no glow of its own.
fn reset_part(look: &mut ssx_core::custom_suits::Look, piece: usize, part: usize) {
    set_part_colour(look, piece, part, None);
    set_part_finish(look, piece, part, (0, 0));
    set_part_glows(look, piece, part, false);
}

/// A part's colour confirmed put first among the recent ones, with its gloss and metal (its own colour too, if its
/// finish was changed; nothing changed, not).
fn remember_part(look: &ssx_core::custom_suits::Look, piece: usize, part: usize) {
    let finish = ssx_core::custom_suits::has_finish(piece).then(|| part_finish(look, piece, part));
    let own = || part_own_colour(piece, part).filter(|_| finish.is_some_and(|f| f != (0, 0)));
    if let Some(c) = part_colour(look, piece, part).or_else(own) {
        ssx_core::board_glow::add_recent(c, finish);
    }
}

/// A custom suit's colour window's colour (`part`'s) kept, if it was changed.
fn keep_wheel(form: &mut SuitForm, part: FormPart, wheel: Option<(f32, f32, f32)>) {
    let changed = wheel.filter(|_| wheel != form.wheel_start);
    match (part, changed) {
        (FormPart::SuitWheel(p, r), _) => {
            if let Some((h, s, b)) = changed {
                set_part_colour(&mut form.look, p, r, Some(ssx_core::board_glow::from_hsv(h, s, b)));
            }
            remember_part(&form.look, p, r);
        }
        (FormPart::SuitGlow, Some((h, s, _))) => {
            let c = ssx_core::board_glow::from_hsv(h, s, 1.0);
            form.look.glow = Some(c);
            ssx_core::board_glow::add_recent(c, None);
        }
        _ => {}
    }
}

/// A row beside a colour window or perks' list clicked (with its swatch): the window's colour kept, then that swatch's window, or
/// whatever else the row opens; none, back onto the rows.
fn shop_beside(fe: &mut FrontEnd, env: &mut FeEnv, to: Option<(usize, Option<usize>)>) {
    let Some(shop) = fe.equipment.shop.as_mut() else { return };
    let Some(mut menu) = shop.perk_menu.take_if(|m| is_window(m) && m.back.is_some()) else { return };
    if let Some(form) = menu.suit.take() {
        let mut form = *form;
        keep_wheel(&mut form, menu.part, menu.wheel);
        let (row, focus) = match (to, menu.part) {
            (Some((row, part)), _) => (row, part.unwrap_or(0)),
            (None, FormPart::SuitWheel(p, r)) => part_row(&form, Some((p, r))),
            (None, FormPart::SuitPerks) => (form.rows.len() + 1, 0),
            (None, _) => part_row(&form, None),
        };
        shop.perk_menu = Some(suit_menu(menu.index, form, row, focus, env));
    } else {
        // (a board's: its glow's as it opened with none yet, still none; its types or perks, none picked)
        let changed = menu.part == FormPart::Palette
            && (menu.form.as_ref().is_some_and(|f| f.glow.is_some()) || menu.wheel != Some(BOARD_WHEEL));
        shop.perk_menu = if changed { Some(menu) } else { menu.back.map(|b| *b) };
        if changed {
            shop_buy_perk(fe, env, 0);
        }
        if let Some(m) = fe.equipment.shop.as_mut().and_then(|s| s.perk_menu.as_mut())
            && let Some((row, _)) = to
        {
            m.cursor = row;
        }
    }
    match to {
        Some((row, _)) => shop_buy_perk(fe, env, row),
        None => sync_perk_menu(fe),
    }
}

/// A board's glow's wheel's colour as it opens with none picked.
const BOARD_WHEEL: (f32, f32, f32) = (0.5, 1.0, 1.0);

/// LB or RB in a custom suit's colour's wheel: its colour kept (if it was changed), and the next swatch's wheel (or the
/// last's) opened, round from the last piece to the first; the keys on the same slider if they were on one.
fn suit_wheel_step(fe: &mut FrontEnd, env: &mut FeEnv, next: bool) {
    let Some(shop) = fe.equipment.shop.as_mut() else { return };
    let Some(menu) = shop.perk_menu.take_if(|m| matches!(m.part, FormPart::SuitWheel(..)) && m.suit.is_some()) else {
        return;
    };
    let (FormPart::SuitWheel(p, r), Some(form)) = (menu.part, menu.suit) else { return };
    let mut form = *form;
    keep_wheel(&mut form, menu.part, menu.wheel);
    let all: Vec<(usize, usize)> = form
        .rows
        .iter()
        .flat_map(
            |(p, parts)| {
                if parts.is_empty() { vec![(*p, ALL_PARTS)] } else { parts.iter().map(|&k| (*p, k)).collect() }
            },
        )
        .collect();
    let at = all.iter().position(|&x| x == (p, r)).unwrap_or(0);
    let n = all.len().max(1);
    let to = all.get(if next { (at + 1) % n } else { (at + n - 1) % n }).copied().unwrap_or((p, r));
    let mut sub = suit_wheel_menu(menu.index, form, Some(to), env);
    let finishes = ssx_core::custom_suits::has_finish(to.0);
    if menu.focus == 1 || (finishes && matches!(menu.focus, GLOSS_FOCUS | METAL_FOCUS)) {
        sub.focus = menu.focus;
    }
    if let Some(shop) = fe.equipment.shop.as_mut() {
        shop.perk_menu = Some(sub);
    }
    fe.play_sound(0);
    sync_perk_menu(fe);
    // (the part it's gone on to pulsed once, to show which it is; stopped as soon as its colour's changed)
    ssx_core::custom_suits::set_flash(Some((flash_parts(to.0, to.1), true)));
}

/// A part's own colour (as the 3-D rider shows it), if it's known.
fn part_own_colour(piece: usize, part: usize) -> Option<[u8; 3]> {
    ssx_core::custom_suits::regions().get(piece)?.get(if part == ALL_PARTS { 0 } else { part }).copied()
}

/// A row's part (`focus`, the swatch the keys are on) as a part of its piece (`ALL_PARTS`: the whole piece).
fn row_part(parts: &[usize], focus: u8) -> usize {
    match parts.len() {
        0 => ALL_PARTS,
        n => parts[usize::from(focus).min(n - 1)],
    }
}

/// A piece's row: its name, and its parts' colours' swatches (as picked, else their own) in a row; its design not
/// known, one swatch (as picked) or "Original" (an imported suit's jacket "Picture").
fn suit_row_label(look: &ssx_core::custom_suits::Look, piece: usize, parts: &[usize]) -> (String, String) {
    use ssx_core::custom_suits as cs;
    let name = cs::piece_name(piece).to_string();
    if !parts.is_empty() {
        let value: String = parts
            .iter()
            .map(|&k| {
                let c = part_colour(look, piece, k).or_else(|| part_own_colour(piece, k)).unwrap_or([128, 128, 128]);
                // (one set to glow: its swatch glowing, in the suit's glow's colour (white, none chosen))
                let glow = cs::hex(look.glow.unwrap_or([255; 3]));
                if part_glows(look, piece, k) {
                    format!("{SWATCH}{}ff{glow}", cs::hex(c))
                } else {
                    format!("{SWATCH}{}00", cs::hex(c))
                }
            })
            .collect();
        return (name, value);
    }
    let value = match part_colour(look, piece, ALL_PARTS) {
        Some(c) => format!("{SWATCH}{}00", cs::hex(c)),
        None => {
            let drawn = look
                .picture
                .as_deref()
                .is_some_and(|p| piece == cs::JACKET || (piece == cs::PANTS && cs::pants_of(p).is_some()));
            if drawn { "Picture".to_string() } else { "Original".to_string() }
        }
    };
    (name, value)
}

/// A custom suit's Glow row's value: its colour's swatch, or one crossed out with none picked.
fn suit_glow_label(look: &ssx_core::custom_suits::Look) -> String {
    look.glow.map_or_else(|| NO_GLOW.to_string(), |c| format!("{SWATCH}{}ff", ssx_core::custom_suits::hex(c)))
}

/// A custom suit's own rows: each piece's (each part of its design's) colour, its glow's, its perk, and Purchase (what
/// it comes to); `cursor` the row highlighted. Made from the "+" tile, B goes back to what to make.
fn suit_menu(index: usize, mut form: SuitForm, cursor: usize, part: usize, env: &mut FeEnv) -> PerkMenu {
    form.rows = suit_rows();
    let mut labels: Vec<(String, String)> =
        form.rows.iter().map(|(p, parts)| suit_row_label(&form.look, *p, parts)).collect();
    labels.push(("Glow".to_string(), suit_glow_label(&form.look)));
    labels.push((
        PERK_TITLE.to_string(),
        form.perks.get(form.perk_at).map_or_else(|| "None".to_string(), |p| p.0.clone()),
    ));
    labels.push(("Purchase".to_string(), env.loc.currency(form.chosen().cost, true)));
    let back = form.look.picture.is_none().then(|| Box::new(suit_choice_menu(index, form.clone())));
    let title = form.name.clone();
    let mut menu = suit_perk_menu(index, title, labels, cursor, FormPart::Suit, form, back, None);
    // (the swatch the keys are on in its row: `focus`)
    menu.focus = part.min(usize::from(u8::MAX)) as u8;
    menu
}

/// A custom suit's perks' list, without the rows it goes back to.
fn suit_perks_of(index: usize, form: SuitForm) -> PerkMenu {
    // (none of them: Y, not a row)
    let items = form.perks.iter().skip(1).map(|p| p.1.clone()).collect();
    let labels = form.perks.iter().skip(1).map(|p| (p.0.clone(), String::new())).collect();
    let (at, step) = (form.perk_at.saturating_sub(1), form.perk_more.clone());
    let menu = suit_perk_menu(index, PERK_TITLE.into(), labels, at, FormPart::SuitPerks, form, None, None);
    PerkMenu { items, step, ..menu }
}

/// A part's colour picked on the wheel (its brightness on the slider under it), or its glow's (`part` none: the
/// wheel alone, at full brightness); its last row Confirm.
fn suit_wheel_menu(index: usize, form: SuitForm, part: Option<(usize, usize)>, env: &mut FeEnv) -> PerkMenu {
    let (row, focus) = part_row(&form, part);
    let back = suit_menu(index, form.clone(), row, focus, env);
    PerkMenu { back: Some(Box::new(back)), ..suit_wheel_of(index, form, part) }
}

/// A part's row (the glow's: none) and its swatch's place in it.
fn part_row(form: &SuitForm, part: Option<(usize, usize)>) -> (usize, usize) {
    match part {
        Some((p, r)) => {
            let at = form.rows.iter().position(|x| x.0 == p).unwrap_or(0);
            (at, form.rows.get(at).and_then(|x| x.1.iter().position(|&k| k == r)).unwrap_or(0))
        }
        None => (form.rows.len(), 0),
    }
}

/// `suit_wheel_menu`, without the rows it goes back to.
fn suit_wheel_of(index: usize, mut form: SuitForm, part: Option<(usize, usize)>) -> PerkMenu {
    use ssx_core::custom_suits as cs;
    let focus = part_row(&form, part).1;
    let (now, title, kind) = match part {
        Some((p, r)) => {
            let parts = form.rows.iter().find(|x| x.0 == p).map_or(0, |x| x.1.len());
            let title = if parts > 1 {
                format!("{} Color {}", cs::piece_name(p), focus + 1)
            } else {
                format!("{} Color", cs::piece_name(p))
            };
            // (at its colour as picked, else its own)
            (part_colour(&form.look, p, r).or_else(|| part_own_colour(p, r)), title, FormPart::SuitWheel(p, r))
        }
        None => (form.look.glow, "Glow Color".to_string(), FormPart::SuitGlow),
    };
    // (a blue to start from, not known; a glow's at full brightness)
    let mut wheel = now.map_or(WHEEL_UNKNOWN, cs::to_hsv);
    if part.is_none() {
        wheel.2 = 1.0;
    }
    // (a part (not hair's) its glow's toggle (on, it glows in the suit's glow's colour when the suit has one), then
    // Confirm (left as it opened (its own colour), it stays its own))
    let mut labels = Vec::new();
    if let Some((p, r)) = part
        && cs::can_glow(p)
    {
        labels.push(("Glow".to_string(), if part_glows(&form.look, p, r) { "On" } else { "Off" }.to_string()));
    }
    labels.push(("Confirm".to_string(), String::new()));
    form.wheel_start = Some(wheel);
    suit_perk_menu(index, title, labels, 0, kind, form, None, Some(wheel))
}

/// The suits' "+" tile chosen: what to make dropped down over it.
fn suit_choose(fe: &mut FrontEnd, env: &mut FeEnv, index: usize) {
    let rider = fe.equipment.rider_name(fe);
    let begun = SUIT_DRAFT.lock().ok().and_then(|d| d.as_ref().filter(|d| d.0 == rider).map(|d| d.1.clone()));
    let Some(form) = suit_form(fe, env, index, begun.unwrap_or_default()) else { return };
    if let Some(shop) = fe.equipment.shop.as_mut() {
        shop.perk_menu = Some(suit_choice_menu(index, form));
    }
    fe.note(format!("equipment: the shop: a custom suit: what to make dropped down over item {index}"));
    fe.play_sound(2);
    sync_perk_menu(fe);
}

/// A custom suit's rows dropped down over the list's `index`th (in `look`).
fn suit_open(fe: &mut FrontEnd, env: &mut FeEnv, index: usize, look: ssx_core::custom_suits::Look) {
    let Some(form) = suit_form(fe, env, index, look) else { return };
    fe.note(format!("equipment: the shop: custom suit {:?} dropped down over item {index}", form.name));
    let menu = suit_menu(index, form, 0, 0, env);
    if let Some(shop) = fe.equipment.shop.as_mut() {
        shop.perk_menu = Some(menu);
    }
    fe.play_sound(2);
    sync_perk_menu(fe);
}

/// A row of a custom suit's drop-down chosen: what to make (made: its rows; imported: a picture asked for); a piece
/// (its colour's wheel); a colour or a perk (back to the rows); Purchase (on to `Buy`, then bought).
fn suit_row(fe: &mut FrontEnd, env: &mut FeEnv, mut menu: PerkMenu, row: usize) {
    use ssx_core::custom_suits as cs;
    let Some(form) = menu.suit.take() else { return };
    let mut form = *form;
    let index = menu.index;
    let open = |fe: &mut FrontEnd, sub: PerkMenu| {
        if let Some(shop) = fe.equipment.shop.as_mut() {
            shop.perk_menu = Some(sub);
        }
        sync_perk_menu(fe);
    };
    match menu.part {
        FormPart::SuitChoice => {
            let label = menu.labels.get(row).map_or("", |l| l.0.as_str());
            if label == SUIT_CONTINUE || label == "Create Suit" {
                if label != SUIT_CONTINUE {
                    form.look = cs::Look::default();
                    form.perk_at = 0;
                }
                form.palette = false;
                let rows = suit_menu(index, form, 0, 0, env);
                open(fe, rows);
            } else {
                // (a picture asked for (a file picker, in the player's own suits' folder); the picture picked, its suit
                // listed first and its drop-down opened)
                crate::render::clear_perk_menu();
                crate::render::set_colour_wheel(None);
                cs::set_preview(None);
                crate::render::gear_goto(index);
                let rider = fe.equipment.rider_name(fe);
                let opened = cs::pick_picture(&rider);
                fe.note(format!(
                    "equipment: the shop: a custom suit's picture asked for ({}, {:?})",
                    if opened { "the picker opened" } else { "the picker not opened" },
                    cs::dir().map(|d| d.join(cs::rider_folder(&rider)))
                ));
            }
        }
        // (Y on its Perk row: none (on its other rows: `take_shop_window_press`))
        FormPart::Suit if row == NONE_ROW => {
            form.perk_at = 0;
            let rows = suit_menu(index, form, menu.cursor, 0, env);
            open(fe, rows);
        }
        FormPart::Suit => {
            if let Some((p, parts)) = form.rows.get(row) {
                // (the part the keys are on in the row (its swatch))
                let (p, r) = (*p, row_part(parts, menu.focus));
                form.palette = true;
                let wheel = suit_wheel_menu(index, form, Some((p, r)), env);
                open(fe, wheel);
            } else if row == form.rows.len() {
                form.palette = true;
                let wheel = suit_wheel_menu(index, form, None, env);
                open(fe, wheel);
            } else if row == form.rows.len() + 1 && form.perks.len() <= 1 {
                // (no perks to pick: left as it is)
                let rows = suit_menu(index, form, row, 0, env);
                open(fe, rows);
            } else if row == form.rows.len() + 1 {
                let rows = suit_menu(index, form.clone(), row, 0, env);
                open(fe, PerkMenu { back: Some(Box::new(rows)), ..suit_perks_of(index, form) });
            } else {
                // (Purchase: on to buying it, as picked)
                let item = form.chosen().clone();
                let rows = suit_menu(index, form, row, 0, env);
                open_buy(fe, env, index, item, Some(rows));
            }
        }
        FormPart::SuitPerks => {
            // (the perk chosen: back to its rows with it)
            form.perk_at = if row == NONE_ROW { 0 } else { row + 1 };
            let at = form.rows.len() + 1;
            let rows = suit_menu(index, form, at, 0, env);
            open(fe, rows);
        }
        FormPart::Buy => {
            // (Purchase: with the perk picked, in its look)
            let Some(item) = menu.items.get(row).cloned() else { return };
            suit_buy(fe, env, index, item, form.look);
        }
        FormPart::SuitWheel(p, r) if row == SUIT_GLOW_ROW && suit_confirm_row(p) > SUIT_GLOW_ROW => {
            // (its glow toggled: the wheel kept as it is, the toggle still highlighted)
            let on = !part_glows(&form.look, p, r);
            set_part_glows(&mut form.look, p, r, on);
            let (wheel, start) = (menu.wheel, form.wheel_start);
            let mut sub = suit_wheel_menu(index, form, Some((p, r)), env);
            sub.wheel = wheel;
            if let Some(f) = sub.suit.as_mut() {
                f.wheel_start = start;
            }
            sub.cursor = SUIT_GLOW_ROW;
            sub.focus = menu.focus;
            fe.note(format!("equipment: the shop: a custom suit's part's glow {}", if on { "on" } else { "off" }));
            open(fe, sub);
        }
        FormPart::SuitWheel(p, r) => {
            // (the wheel as it opened, on a part left as it was: still as it was)
            let untouched = part_colour(&form.look, p, r).is_none() && menu.wheel == form.wheel_start;
            let colour = match (row, menu.wheel) {
                (row, Some((h, s, b))) if row == suit_confirm_row(p) && !untouched => {
                    Some(ssx_core::board_glow::from_hsv(h, s, b))
                }
                _ => None,
            };
            set_part_colour(&mut form.look, p, r, colour);
            if row == suit_confirm_row(p) {
                remember_part(&form.look, p, r);
            }
            let at = form.rows.iter().position(|x| x.0 == p).unwrap_or(0);
            let focus = form.rows.get(at).and_then(|x| x.1.iter().position(|&k| k == r)).unwrap_or(0);
            // (Confirm (or X, Done): on to the next swatch (the piece's next part, else the next piece's first, after
            // the last piece the Glow row), ready for A; none (Original): kept on this one)
            let (at, focus) = if row == suit_confirm_row(p) {
                let n = form.rows.get(at).map_or(1, |x| x.1.len());
                if focus + 1 < n { (at, focus + 1) } else { (at + 1, 0) }
            } else {
                (at, focus)
            };
            let rows = suit_menu(index, form, at, focus, env);
            open(fe, rows);
        }
        FormPart::SuitGlow => {
            // (Confirm: the colour shown, moved or not; Y: none)
            form.look.glow = match (row, menu.wheel) {
                (0, Some((h, s, _))) => Some(ssx_core::board_glow::from_hsv(h, s, 1.0)),
                _ => None,
            };
            if let Some(c) = form.look.glow {
                ssx_core::board_glow::add_recent(c, None);
            }
            let at = form.rows.len();
            let rows = suit_menu(index, form, at, 0, env);
            open(fe, rows);
        }
        _ => {}
    }
}

/// A custom suit bought (`item`: with the perk picked, if any), in its look; the drop-down shut.
fn suit_buy(
    fe: &mut FrontEnd,
    env: &mut FeEnv,
    index: usize,
    item: ssx_assets::career::store::StoreItem,
    look: ssx_core::custom_suits::Look,
) {
    crate::render::clear_perk_menu();
    crate::render::set_colour_wheel(None);
    ssx_core::custom_suits::set_preview(None);
    crate::render::gear_goto(index);
    // (its name the game's for it, "Custom" in it (its rider's, its rarity, its number kept))
    shop_purchase_named(fe, env, item, None, None, None, Some(look));
}

/// The custom suits' last look at their folder.
static SUITS_LOOKED: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// The player's own suits kept to their folder: the picture picked by the "+" tile's file picker listed (first,
/// after the "+"), its suit highlighted and its drop-down opened; and, the folder looked at once a second while the
/// suits' jackets are listed, a picture added or taken out of it shown there.
fn custom_suit_watch(fe: &mut FrontEnd, env: &mut FeEnv) {
    let suits_shown = |fe: &FrontEnd| {
        fe.equipment.shop.as_ref().is_some_and(|s| s.kind == 0 && s.suit_plus && !s.on_buttons && s.perk_menu.is_none())
            && shop_window_open(fe)
    };
    if let Some(picked) = ssx_core::custom_suits::take_picked() {
        match picked {
            Some(file) if suits_shown(fe) => {
                fe.note(format!("equipment: the shop: a custom suit's picture {file:?} picked"));
                shop_fill(fe, env, 0);
                if let Some(at) = fe
                    .equipment
                    .shop
                    .as_ref()
                    .and_then(|s| s.custom_suits.iter().position(|f| *f == file))
                    .map(|i| i + 1)
                {
                    fe.equipment.hovered = Some((List::Items, at));
                    crate::render::gear_hold(at);
                    let look = ssx_core::custom_suits::Look { picture: Some(file), ..Default::default() };
                    suit_open(fe, env, at, look);
                }
            }
            Some(file) => fe.note(format!("equipment: the shop: {file:?} picked, the suits' list no longer shown")),
            None => fe.note("equipment: the shop: no custom suit's picture picked"),
        }
    }
    if !suits_shown(fe) {
        return;
    }
    {
        let Ok(mut w) = SUITS_LOOKED.lock() else { return };
        // (deleted by the game itself (to the Recycle Bin): looked at again at once)
        let now_wanted = ssx_core::custom_suits::take_changed();
        if !now_wanted && w.is_some_and(|t| t.elapsed().as_secs_f32() < 1.0) {
            return;
        }
        *w = Some(std::time::Instant::now());
    }
    let now = ssx_core::custom_suits::list(&fe.equipment.rider_name(fe));
    if fe.equipment.shop.as_ref().is_some_and(|s| s.custom_suits == now) {
        return;
    }
    let at = fe.equipment.hovered.filter(|h| h.0 == List::Items).map(|h| h.1);
    shop_fill(fe, env, 0);
    if let Some(at) = at {
        let n = fe.equipment.shop.as_ref().map_or(0, |s| s.items.len());
        crate::render::gear_goto(at.min(n.saturating_sub(1)));
    }
}

/// The drop-down's row chosen: one of its lists opened or picked from, its last drop-down opened, or (Purchase) the
/// item bought as picked, the drop-down shut.
fn shop_buy_perk(fe: &mut FrontEnd, env: &mut FeEnv, row: usize) {
    let Some(mut menu) = fe.equipment.shop.as_mut().and_then(|s| s.perk_menu.take()) else { return };
    // (Y: no row of its own)
    let none = row == NONE_ROW && takes_none(&menu);
    let Some(item) = (if none { menu.none.as_ref().or(menu.items.first()) } else { menu.items.get(row) }).cloned()
    else {
        crate::render::clear_perk_menu();
        return;
    };
    fe.note(format!(
        "equipment: the shop: {} {} ({}) chosen",
        menu.title.to_lowercase(),
        if none { -1 } else { row as i64 },
        if none { "None" } else { menu.labels.get(row).map_or("", |l| l.0.as_str()) }
    ));
    // (a custom suit's drop-down: its own)
    if menu.suit.is_some() {
        suit_row(fe, env, menu, row);
        return;
    }
    // (a board's drop-down: a row opens its list (or the glow's colour wheel); a list's row picked, back to the
    // board's rows; Purchase on to `Buy`)
    if menu.part != FormPart::None
        && let Some(form) = menu.form.take()
    {
        let mut form = *form;
        let index = menu.index;
        let open = |fe: &mut FrontEnd, sub: PerkMenu| {
            if let Some(shop) = fe.equipment.shop.as_mut() {
                shop.perk_menu = Some(sub);
            }
            sync_perk_menu(fe);
        };
        match menu.part {
            // (Y on its Perk or Glow row: none)
            FormPart::Form if none => {
                if menu.labels.get(menu.cursor).is_some_and(|l| l.0 == PERK_TITLE) {
                    form.perk_at = 0;
                } else {
                    form.glow = None;
                }
            }
            FormPart::Form => {
                let has_types = !form.types.is_empty();
                // (its rows: Type (if it has types), Perk, Glow, Purchase; Purchase with no type picked yet: the
                // types listed to pick one)
                let what = row + usize::from(!has_types);
                let what = if what == 3 && has_types && form.type_at >= form.types.len() { 0 } else { what };
                let back = |form: &BoardForm, cursor: usize, env: &mut FeEnv| {
                    Some(Box::new(form_menu(index, form.clone(), cursor, env)))
                };
                match what {
                    0 => {
                        let labels = form.types.iter().map(|t| (t.0.clone(), String::new())).collect();
                        let items = form.types.iter().map(|t| t.1.clone()).collect();
                        let sub = PerkMenu {
                            index,
                            items,
                            labels,
                            cursor: if form.type_at < form.types.len() { form.type_at } else { 0 },
                            title: "Type".into(),
                            step: String::new(),
                            types: false,
                            back: back(&form, row, env),
                            part: FormPart::Types,
                            form: Some(Box::new(form)),
                            wheel: None,
                            focus: 0,
                            suit: None,
                            none: None,
                        };
                        open(fe, sub);
                        return;
                    }
                    // (no perks to pick: left as it is)
                    1 if form.perks.len() <= 1 => {
                        let rows = form_menu(index, form, row, env);
                        open(fe, rows);
                        return;
                    }
                    1 => {
                        let (perks, at) = (form.perks.clone(), form.perk_at);
                        let rows = form_menu(index, form, row, env);
                        let sub = form_perk_menu(index, &perks, at, rows, env.loc);
                        open(fe, sub);
                        return;
                    }
                    2 => {
                        let wheel = form.glow.map_or(BOARD_WHEEL, |g| (g.0, g.1, 1.0));
                        let sub = PerkMenu {
                            index,
                            items: vec![item],
                            labels: vec![("Confirm".to_string(), String::new())],
                            cursor: 0,
                            title: "Glow Color".into(),
                            step: String::new(),
                            types: false,
                            back: back(&form, row, env),
                            part: FormPart::Palette,
                            form: Some(Box::new(form)),
                            wheel: Some(wheel),
                            focus: WHEEL_ACTIVE,
                            suit: None,
                            none: None,
                        };
                        open(fe, sub);
                        return;
                    }
                    _ => {
                        // (Purchase: what it comes to, as picked)
                        let Some(picked) = form.perks.get(form.perk_at).map(|p| p.1.clone()) else { return };
                        let rows = form_menu(index, form, row, env);
                        open_buy(fe, env, index, picked, Some(rows));
                        return;
                    }
                }
            }
            FormPart::Buy => {
                // (Purchase: the board as picked, its name with its type and its glow in it)
                let bought = item;
                let kind_name = form.types.get(form.type_at).map(|t| t.0.as_str());
                let name = board_name(&form.name, kind_name, form.glow.is_some());
                crate::render::clear_perk_menu();
                crate::render::set_colour_wheel(None);
                ssx_core::board_glow::set_preview(None);
                ssx_core::custom_suits::set_preview(None);
                crate::render::gear_goto(index);
                shop_purchase_named(fe, env, bought, form.glow.map(glow_of), Some(name), form.texture.clone(), None);
                return;
            }
            FormPart::Types => {
                if form.type_at != row {
                    form.type_at = row;
                    // (the perks again, with the type picked; the one picked kept, by its name)
                    let kept = form.perks.get(form.perk_at).map(|p| p.0.clone());
                    let typed = form.types.get(row).map(|t| t.1.clone());
                    if let (Some(typed), Some(inv)) = (typed, fe.equipment.inv.as_ref()) {
                        form.perks = form_perks(inv, fe, env, &typed);
                    }
                    form.perk_at = kept.and_then(|k| form.perks.iter().position(|p| p.0 == k)).unwrap_or(0);
                }
            }
            FormPart::Perks => form.perk_at = if none { 0 } else { row + 1 },
            FormPart::Palette => {
                form.glow = if row == 0 { menu.wheel } else { None };
                if let Some((h, s, _)) = form.glow {
                    ssx_core::board_glow::add_recent(ssx_core::board_glow::from_hsv(h, s, 1.0), None);
                }
            }
            _ => {}
        }
        // (the board's information: its type's stats (with its perk), once a type's picked; its name with its type and
        // glow in it, as it'll be bought)
        let shown = form
            .types
            .get(form.type_at)
            .map(|_| form.perks.get(form.perk_at).map_or_else(|| form.types[form.type_at].1.clone(), |p| p.1.clone()));
        let kind_name = form.types.get(form.type_at).map(|t| t.0.as_str());
        let name = board_name(&form.name, kind_name, form.glow.is_some());
        show_board_stats(fe, env, index, shown.as_ref(), Some(name));
        // (back to the board's rows, the one that opened the list highlighted)
        let cursor = if menu.part == FormPart::Form { menu.cursor } else { menu.back.as_ref().map_or(0, |b| b.cursor) };
        let rows = form_menu(index, form, cursor, env);
        open(fe, rows);
        return;
    }
    // (gear's Purchase with no type picked yet: onto its types, to pick one)
    if menu.part == FormPart::GearBuy && row + 1 == menu.items.len() && !type_picked(&menu) {
        menu.cursor = 0;
        if let Some(shop) = fe.equipment.shop.as_mut() {
            shop.perk_menu = Some(menu);
        }
        sync_perk_menu(fe);
        return;
    }
    // (a numbered suit's perk (or Y, none) or gear's type: ticked, Purchase's price with it, the highlight left on it)
    if matches!(menu.part, FormPart::SuitBuy | FormPart::GearBuy) && (none || row + 1 < menu.items.len()) {
        let last = menu.items.len() - 1;
        for (i, l) in menu.labels.iter_mut().enumerate().take(last) {
            l.1 = if !none && i == row { crate::render::PICKED.to_string() } else { String::new() };
        }
        menu.labels[last].1 = env.loc.currency(item.cost, true);
        menu.items[last] = item;
        if !none {
            menu.cursor = row;
        }
        if let Some(shop) = fe.equipment.shop.as_mut() {
            shop.perk_menu = Some(menu);
        }
        sync_perk_menu(fe);
        return;
    }
    if !matches!(menu.part, FormPart::Buy | FormPart::SuitBuy | FormPart::GearBuy) {
        if !none {
            menu.cursor = row;
        }
        open_buy(fe, env, menu.index, item, Some(menu));
        return;
    }
    crate::render::clear_perk_menu();
    crate::render::set_colour_wheel(None);
    ssx_core::board_glow::set_preview(None);
    ssx_core::custom_suits::set_preview(None);
    crate::render::gear_goto(menu.index);
    shop_purchase_named(fe, env, item, None, None, None, None);
}

/// An item of the shop's bought: paid for and kept, as the store's items are; a board given a glow round its sides
/// (`edge`, its colour) and a name of its own (its type and glow in it).
fn shop_purchase_named(
    fe: &mut FrontEnd,
    env: &mut FeEnv,
    mut item: ssx_assets::career::store::StoreItem,
    edge: Option<ssx_core::board_glow::Glow>,
    name: Option<String>,
    texture: Option<String>,
    suit: Option<ssx_core::custom_suits::Look>,
) {
    if item.cost > i64::from(env.values.int(0x228)) {
        env.nav_events.push("go_to_equip_not_enough_money_popup".into());
        return;
    }
    if kind_count(fe) >= KIND_LIMIT || env.values.int(0x64) >= INVENTORY_LIMIT {
        env.nav_events.push("equip_open_inventory_full".into());
        return;
    }
    let kind = item.kind;
    // (a board's the rider's who bought it: only in his inventory, not every rider's)
    if kind == 1 && item.charlock == 0 {
        item.charlock = fe.equipment.inv.as_ref().map_or(0, |i| i.rider);
    }
    match fe.profile.buy_design(&item) {
        Ok(id) => {
            // (the key may be a sold item's: nothing of that one's kept for this)
            ssx_core::board_glow::forget(id, 1);
            if let Some(inv) = fe.equipment.inv.as_mut()
                && let Some(new) = usize::try_from(kind).ok().and_then(|k| inv.new_items.get_mut(k))
            {
                new.push((id, 1));
            }
            fe.note(format!("equipment: bought from the shop: {:#010x} for {}", id, item.cost));
            if let Some(c) = edge {
                ssx_core::board_glow::set(id, 1, Some(c));
                fe.note(format!("equipment: its sides glow #{}", ssx_core::board_glow::hex(c)));
            }
            if let Some(n) = name {
                fe.note(format!("equipment: named {n:?}"));
                ssx_core::board_glow::set_name(id, 1, Some(n));
            }
            if let Some(t) = texture {
                fe.note(format!("equipment: drawn in the player's picture {t:?}"));
                ssx_core::custom_boards::set_owned(id, 1, &t);
            }
            if let Some(l) = suit {
                fe.note(format!("equipment: a custom suit: {}", ssx_core::custom_suits::encode(&l)));
                ssx_core::custom_suits::set_owned(id, 1, &l);
                if l.picture.is_none()
                    && let Ok(mut d) = SUIT_DRAFT.lock()
                {
                    *d = None;
                }
            }
            let adj = env.values.int(0x93);
            env.values.set_int(0x93, adj.wrapping_sub(i32::try_from(item.cost).unwrap_or(i32::MAX)));
            after_purchase(fe, env, kind, (id, 1));
            fe.equipment.purchase_result = true;
            fe.publish.push("dp_equipment_purchase_result".into());
        }
        Err(e) => fe.note(format!("equipment: the shop's purchase refused: {e:?}")),
    }
}

/// How long the options must have been up before the shop opens (seconds).
const SHOP_READY_SECS: f64 = 0.25;
/// The shop's window open without the menus showing it (opened as they were still changing their own state, which
/// they then kept: the game sure it's open, the options and the shop button dead): this long after it opened, and
/// unshown for a while together (not a frame's gap), shut again (seconds) and, a few times, opened again (once they've
/// settled it shows); then left shut, the options working.
const SHOP_UNSEEN_AFTER_SECS: f64 = 0.5;
const SHOP_UNSEEN_FOR_SECS: f64 = 0.35;
const SHOP_RETRIES: u8 = 5;

fn options_settled(fe: &FrontEnd) -> bool {
    fe.equipment.ready_at.is_some_and(|t| fe.time - t >= SHOP_READY_SECS)
}

/// The options' time up kept; and the shop's window open while the menus don't show it (opened as they changed their
/// own state, say): shut, so the options (and the shop button) work again, not left waiting on a window not there.
fn shop_watch(fe: &mut FrontEnd, env: &mut FeEnv) {
    let now = fe.time;
    let eq = &mut fe.equipment;
    if fe.screen == screens::id::EQUIPMENT && matches!(eq.state, state::READY | state::READY_CATEGORY) {
        eq.ready_at.get_or_insert(now);
    } else {
        eq.ready_at = None;
    }
    if !shop_window_open(fe) {
        let eq = &mut fe.equipment;
        (eq.shop_opened_at, eq.shop_unseen_at) = (None, None);
        return;
    }
    let shown = crate::render::shop_window_drawn();
    let eq = &mut fe.equipment;
    let opened = *eq.shop_opened_at.get_or_insert(now);
    if shown {
        eq.shop_unseen_at = None;
        eq.shop_retries = 0;
        return;
    }
    let unseen = *eq.shop_unseen_at.get_or_insert(now);
    if now - opened >= SHOP_UNSEEN_AFTER_SECS && now - unseen >= SHOP_UNSEEN_FOR_SECS {
        let again = fe.equipment.shop_retries < SHOP_RETRIES;
        fe.note(format!(
            "equipment: the shop's window open but not shown by the menus: shut{}",
            if again { ", to be opened again" } else { "" }
        ));
        // (quietly: no shutting sound)
        let sounds = fe.ui_sounds.len();
        shop_close(fe, env);
        fe.ui_sounds.truncate(sounds);
        let eq = &mut fe.equipment;
        (eq.shop_opened_at, eq.shop_unseen_at) = (None, None);
        if again {
            eq.shop_retries += 1;
            eq.shop_presses.push(ShopPress::Open);
        } else {
            eq.shop_retries = 0;
            set_shop_focus(fe, false);
        }
    }
}

/// The shop's buttons pressed since the last update (they need the menus' text and values).
fn shop_presses(fe: &mut FrontEnd, env: &mut FeEnv) {
    let mut held = Vec::new();
    for press in std::mem::take(&mut fe.equipment.shop_presses) {
        // (opened or shut as the menus still move (clicked again as it shuts, say): held till they're still, or a
        // while at most (nothing drawn, say); the menus' screen would be left half way, the options gone)
        let still = match press {
            ShopPress::Open => crate::render::shop_settled() && options_settled(fe),
            _ => true,
        };
        if !still {
            let since = *fe.equipment.shop_held.get_or_insert(fe.time);
            if fe.time - since < SHOP_HOLD_MAX_SECS {
                held.push(press);
                continue;
            }
        }
        if matches!(press, ShopPress::Open) {
            fe.equipment.shop_held = None;
        }
        match press {
            ShopPress::Open => shop_open(fe, env),
            ShopPress::Back => {
                if empty_window(fe) {
                    actions::close_window(fe, env);
                } else if empty_shop(fe) {
                    shop_back(fe, env);
                }
            }
            _ if !shop_window_open(fe) => {}
            ShopPress::Perk(row) => shop_buy_perk(fe, env, row),
            ShopPress::Beside(to) => shop_beside(fe, env, to),
            ShopPress::Swatch(next) => suit_wheel_step(fe, env, next),
            ShopPress::Favourite => shop_favourite(fe, env),
            ShopPress::DeleteCustom => shop_delete_custom(fe),
            // (its perks dropped down, or its kinds' buttons highlighted: no rarity or glow to change)
            ShopPress::Rarity | ShopPress::Glow
                if fe.equipment.shop.as_ref().is_some_and(|s| s.perk_menu.is_some() || s.on_buttons) => {}
            ShopPress::Rarity => {
                let Some((kind, glow)) = fe.equipment.shop.as_ref().map(|s| (s.kind, s.glow)) else { continue };
                let rarities = fe
                    .equipment
                    .inv
                    .as_ref()
                    .map(|i| i.shop_rarities(&fe.career, &fe.profile, env.loc, kind, glow))
                    .unwrap_or_default();
                if let Some(shop) = fe.equipment.shop.as_mut()
                    && !rarities.is_empty()
                {
                    let at = rarities.iter().position(|&r| r == shop.rarity).map_or(0, |i| (i + 1) % rarities.len());
                    shop.rarity = rarities[at];
                }
                fe.play_sound(0);
                shop_fill(fe, env, kind);
            }
            ShopPress::Glow => {
                if let Some(shop) =
                    fe.equipment.shop.as_mut().filter(|s| s.kind == 0 && s.rarity == inventory::SHOP_LEGENDARY)
                {
                    shop.glow = !shop.glow;
                    SHOP_GLOW.store(shop.glow, std::sync::atomic::Ordering::Relaxed);
                    fe.play_sound(0);
                    // (the highlight kept where it was in the list (the glowing suits' list and the others' alike), not
                    // back at its start)
                    let at = fe.equipment.hovered.filter(|h| h.0 == List::Items).map(|h| h.1);
                    shop_fill(fe, env, 0);
                    let n = fe.equipment.shop.as_ref().map_or(0, |s| s.ui.len());
                    if let Some(at) = at.filter(|_| n > 0) {
                        crate::render::gear_goto(at.min(n - 1));
                    }
                }
            }
            ShopPress::Preview(k) => {
                if fe.equipment.shop.as_ref().is_some_and(|s| s.on_buttons && s.button == k && s.kind != k) {
                    if let Some(shop) = fe.equipment.shop.as_mut() {
                        shop.rarity = inventory::SHOP_LEGENDARY;
                        shop.suit_top = None;
                    }
                    shop_fill(fe, env, k);
                    if let Some(shop) = fe.equipment.shop.as_mut() {
                        shop.on_buttons = true;
                    }
                }
            }
            ShopPress::Kind(k) => {
                // (each kind's list Legendary at first)
                if let Some(shop) = fe.equipment.shop.as_mut() {
                    shop.button = k;
                    shop.rarity = inventory::SHOP_LEGENDARY;
                    shop.suit_top = None;
                }
                shop_fill(fe, env, k);
                // (into its list, its first item highlighted)
                if let Some(shop) = fe.equipment.shop.as_mut() {
                    shop.on_buttons = false;
                }
            }
        }
    }
    if held.is_empty() {
        fe.equipment.shop_held = None;
    }
    fe.equipment.shop_presses.extend(held);
    // (the shop's window shut some other way: gone)
    if fe.equipment.shop.is_some() && (fe.screen != screens::id::EQUIPMENT || fe.equipment.state != state::GEAR) {
        fe.equipment.shop = None;
    }
}

/// The Custom Event Menus mod: the D-pad and buttons for the shop button, taken (not for the screen's script): left
/// from the Suit or the Board onto it; on it, right back to them, A the shop, B back.
pub fn take_shop_press(fe: &mut FrontEnd, button: crate::game::input::Button) -> bool {
    use crate::game::input::Button;
    if !shop_reachable(fe) {
        if fe.equipment.shop_focus {
            set_shop_focus(fe, false);
        }
        return false;
    }
    // (A on a locked slot: nothing (but the menus' "can't" sound))
    if button == Button::DigitalOne && !fe.equipment.shop_focus && data::slot_locked(fe) {
        fe.play_sound(LOCKED_SOUND);
        return true;
    }
    // (X: no Optimize on the gear steps (its button's gone): the press taken, so nothing happens)
    if button == Button::DigitalFour {
        return true;
    }
    if fe.equipment.shop_focus {
        match button {
            // (right: back to the Suit or the Board, whichever was last)
            Button::DpadRight => {
                set_shop_focus(fe, false);
                crate::render::go_to_option(
                    i32::from(LAST_SIDE.load(std::sync::atomic::Ordering::Relaxed) == ROW_BOARD),
                    false,
                );
            }
            // (back: on to the menus, out of the equipment screen as from the options, the shop button highlighted till
            // it's gone)
            Button::DigitalTwo => return false,
            Button::DigitalOne => open_shop(fe),
            // (up to Start Run, down to Gear, as from the options beside it)
            Button::DpadUp | Button::DpadDown => {
                set_shop_focus(fe, false);
                crate::render::leave_shop(button == Button::DpadUp);
            }
            Button::DpadLeft => {}
            _ => return false,
        }
        return true;
    }
    if button == Button::DpadLeft && matches!(fe.equipment.category, 1 | 2) && !crate::render::start_run_lit() {
        set_shop_focus(fe, true);
        return true;
    }
    // (down from Start Run, up from Gear: back to whichever of the Suit, the Board and the shop button was last)
    let last = LAST_ROW.load(std::sync::atomic::Ordering::Relaxed);
    let start = crate::render::start_run_lit();
    let into_row =
        (button == Button::DpadDown && start) || (button == Button::DpadUp && !start && fe.equipment.category == 3);
    if into_row {
        match last {
            ROW_SHOP => {
                set_shop_focus(fe, true);
                return true;
            }
            // (down from Start Run the screen goes to the Suit itself; up from Gear, to the Board)
            ROW_SUIT if !start => {
                fe.play_sound(0);
                crate::render::go_to_option(0, false);
                return true;
            }
            ROW_BOARD if start => {
                crate::render::go_to_option(1, true);
                return true;
            }
            _ => {}
        }
    }
    false
}

/// Whether the added menus take a press (as a pad's D-pad and buttons are, before the game's menus): Start on the gear
/// steps, the suit window's Y and X, B in an empty window, the shop button and the shop's window and drop-downs, and
/// the suit window's list wrapping round. (The game's own input takes pads' presses so; a test script's go here too.)
pub fn added_menus_take(fe: &mut FrontEnd, button: crate::game::input::Button, device: u8) -> bool {
    take_start_press(fe, button, device)
        || take_suit_press(fe, button)
        || take_sell_press(fe, button)
        || take_empty_back(fe, button)
        || take_shop_press(fe, button)
        || take_shop_window_press(fe, button)
        || take_grid_wrap(fe, button)
}

/// The menus' sound for a choice that can't be made.
const LOCKED_SOUND: i32 = 3;

/// Which of the Suit, the Board and the shop button was highlighted last (where up from Gear and down from Start Run
/// go back to).
static LAST_ROW: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(ROW_SUIT);
/// Which of the Suit and the Board was highlighted last (where right from the shop button goes back to).
static LAST_SIDE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(ROW_SUIT);
const ROW_SUIT: u8 = 0;
const ROW_BOARD: u8 = 1;
const ROW_SHOP: u8 = 2;

/// The longest the suit window's list waits for the window to shrink back (its drawing not seen, say).
const COLLAPSE_MAX_SECS: f64 = 1.0;
/// The longest the shop's opening or shutting waits for the menus to be still.
const SHOP_HOLD_MAX_SECS: f64 = 1.0;

/// The HD Icons mod: every icon the menus can show (their pictures' names): each rider's shop's suits (glowing and
/// not), boards, gear and mods, as the shop lists them (a suit's jacket with each pair of pants, each pair with each
/// jacket; the owned ones among them).
fn all_icon_names(
    base: &inventory::Inventory,
    career: &ssx_assets::career::CareerDb,
    profile: &ssx_assets::career::profile::Profile,
    loc: &mut crate::game::loc::Localization,
) -> Vec<String> {
    let mut out = std::collections::BTreeSet::new();
    let riders: Vec<u32> = career.riders.iter().map(|r| r.key).collect();
    for rider in riders {
        let mut inv = base.clone();
        inv.rider = rider;
        for kind in 0..4i64 {
            let glows: &[bool] = if kind == 0 { &[false, true] } else { &[false] };
            for &glow in glows {
                let rarities = inv.shop_rarities(career, profile, loc, kind, glow);
                let Some(rarity) = rarities
                    .iter()
                    .copied()
                    .find(|&r| r == inventory::SHOP_LEGENDARY)
                    .or_else(|| rarities.iter().copied().max())
                else {
                    continue;
                };
                // (suits: their jackets as listed first too (their pants faint))
                let mut list = inv.shop_list(career, profile, loc, kind, rarity, glow);
                if kind == 0 {
                    list.extend(inv.shop_list_with(
                        career,
                        profile,
                        loc,
                        kind,
                        rarity,
                        glow,
                        inventory::SuitPick::Tops,
                    ));
                }
                for (_, u, _) in list {
                    for p in [&u.asset, &u.secondary] {
                        if p.to_ascii_lowercase().contains("equipmenticons/") {
                            out.insert(ssx_core::icon_studio::icon_name(p));
                        }
                    }
                }
            }
        }
    }
    out.into_iter().collect()
}

pub fn update(fe: &mut FrontEnd, env: &mut FeEnv) {
    show_gear_type(fe, env);
    // (the HD Icons mod: every icon the menus can show listed once, to be baked up front)
    // (on a thread of its own: some twenty thousand, half a second the equipment screen was frozen for)
    if ssx_core::icon_studio::bake_listing_wanted()
        && let Some(inv) = fe.equipment.inv.clone()
    {
        ssx_core::icon_studio::bake_listing_begun();
        let (career, profile, mut loc) = (fe.career.clone(), fe.profile.clone(), env.loc.clone());
        let listed = std::thread::Builder::new().name("icons list".into()).spawn(move || {
            ssx_core::icon_studio::bake_list(all_icon_names(&inv, &career, &profile, &mut loc));
        });
        if let Err(e) = listed {
            fe.note(format!("equipment: the icons not listed for baking: {e}"));
        }
    }
    if fe.equipment.shop_focus && !shop_reachable(fe) {
        set_shop_focus(fe, false);
    }
    // (the Suit, the Board or the shop button highlighted: kept, by keys, pad or mouse alike)
    if shop_reachable(fe) {
        if fe.equipment.shop_focus {
            LAST_ROW.store(ROW_SHOP, std::sync::atomic::Ordering::Relaxed);
        } else if !crate::render::start_run_lit() && matches!(fe.equipment.category, 1 | 2) {
            let row = if fe.equipment.category == 1 { ROW_SUIT } else { ROW_BOARD };
            LAST_ROW.store(row, std::sync::atomic::Ordering::Relaxed);
            LAST_SIDE.store(row, std::sync::atomic::Ordering::Relaxed);
        }
    }
    if let Some(left) = fe.equipment.inv.as_ref().and_then(|i| i.store.shown_special_left((fe.time * 1000.0) as i64)) {
        env.values.set_int(LIMITED_TIME_OFFER, i32::try_from(left).unwrap_or(i32::MAX));
    }
    if fe.equipment.state == state::GEAR {
        if env.values.is_dirty(LIMITED_TIME_OFFER) {
            fe.equipment.offer_ms = env.values.int(LIMITED_TIME_OFFER);
        }
        let eq = &mut fe.equipment;
        let shown = eq.store.iter().any(|u| u.has(flag::SPECIAL)).then(|| i64::from(eq.offer_ms.max(0)) / 1000);
        if shown != eq.offer_shown {
            eq.offer_shown = shown;
            fe.publish.push("dp_limited_time_offer".into());
        }
    }
    if std::mem::take(&mut fe.equipment.favourite_press) {
        actions::toggle_favourite(fe, env);
    }
    shop_watch(fe, env);
    shop_presses(fe, env);
    custom_board_watch(fe, env);
    custom_suit_watch(fe, env);
    shop_button_title(fe);
    // (the shop's window's item information drawn again, the menus put right for it)
    if crate::render::take_info_refresh() {
        fe.publish.push("dp_selected_gear_info".into());
    }
    let shop = fe.equipment.shop.as_ref().filter(|_| shop_window_open(fe));
    crate::render::set_shop_window(shop.map(|s| (s.kind, s.on_buttons, s.button)));
    // (the suit window's title, its gear window up: the kind of item it lists ("Suits"), not "Inventory")
    let title = (fe.equipment.state == state::GEAR && fe.equipment.category != 0).then(|| {
        let cat = fe.equipment.category;
        let plural = env.loc.text(&format!("TXT_INV_VIEW_MORE_CAT{cat}"));
        if plural.trim().is_empty() || plural.starts_with("TXT_") {
            env.loc.text(&format!("TXT_EQUIP_CAT{cat}_NAME"))
        } else {
            plural
        }
    });
    // (the shop's: "Shop")
    let title = match shop {
        Some(_) => Some("Shop".to_string()),
        None => title,
    };
    // (the mods' menus only: off, the game's own title)
    let cem = ssx_core::rider_showcase::enabled();
    crate::render::set_inventory_title(title.filter(|_| cem));
    // (the shop's perks' drop-down, as it is (none once the shop's window is gone))
    sync_perk_menu(fe);
    // (and the count of its kind's items, and how many it can hold, at its top right: suits, boards, gear and mods)
    let count = (fe.equipment.state == state::GEAR && (1..=4).contains(&fe.equipment.category) && shop.is_none())
        .then(|| (kind_count(fe), KIND_LIMIT));
    crate::render::set_inventory_count(count.filter(|_| cem));
    // (the window shrunk back from its items all shown (or out of the suit window, or a while gone): eight, View
    // More beside them)
    if let Some(since) = fe.equipment.collapsing {
        if fe.equipment.state != state::GEAR {
            fe.equipment.collapsing = None;
        } else if crate::render::gear_shrunk() || fe.time - since > COLLAPSE_MAX_SECS {
            fe.equipment.collapsing = None;
            data::publish_list(fe, "dp_equipment_items");
        }
    }
    if std::mem::take(&mut fe.equipment.sell_press) {
        actions::sell_hovered(fe, env);
    }
    // (the suit window, its items all shown: "(X) Sell" and "(Y) Favorite" beside "(A) Equip", for the hovered item)
    let open = view_more_open(fe);
    let now = fe.time;
    if fe.equipment.sell_armed.is_some_and(|(_, t)| !open || now - t > SELL_CONFIRM_SECS) {
        fe.equipment.sell_armed = None;
    }
    let hovered = fe.equipment.hovered.filter(|h| open && h.0 == List::Items).and_then(|h| fe.equipment.list.get(h.1));
    let hovered = hovered.filter(|u| !u.has(flag::EMPTY) && !inventory::is_mystery(u));
    let sell = hovered.filter(|u| u.has(flag::SELLABLE)).map(|u| {
        let armed = fe.equipment.sell_armed.is_some_and(|(k, _)| k == (u.key, u.src));
        (if armed { "Confirm Sell" } else { "Sell" }).to_string()
    });
    let favourite = hovered
        .filter(|_| favourite_kinds(fe.equipment.category))
        .map(|u| (if inventory::favorites::is_favourite(u) { "Unfavorite" } else { "Favorite" }).to_string());
    // (the shop: "(X) <rarity>" (the next one), and for suits "(Y) Glowing" or "(Y) Not Glowing")
    // (the shop's own boards and imported suits: "(RB) Delete" ("Confirm Delete" once pressed))
    let custom = shop_window_open(fe).then(|| hovered_custom(fe)).flatten();
    let armed = DELETE_ARMED
        .lock()
        .ok()
        .and_then(|a| a.clone())
        .filter(|(f, t)| custom.as_ref().map(|c| &c.0) == Some(f) && now - t <= SELL_CONFIRM_SECS);
    if armed.is_none()
        && let Ok(mut a) = DELETE_ARMED.lock()
    {
        *a = None;
    }
    let delete = custom.map(|_| (if armed.is_some() { "Confirm Delete" } else { "Delete" }).to_string());
    let (sell, favourite) = match fe.equipment.shop.as_ref().filter(|_| shop_window_open(fe)) {
        // (its perks dropped down, or its kinds' buttons highlighted (no item): neither)
        Some(s) if s.perk_menu.is_some() || s.on_buttons => (None, None),
        Some(s) => (
            Some(rarity_name(s.rarity).to_string()),
            // (legendary suits only: the others never glow; boards: the highlighted one a favourite, or not)
            if s.kind == 1 {
                let at = fe.equipment.hovered.filter(|h| h.0 == List::Items).map(|h| h.1);
                at.and_then(|i| s.items.get(i)).map(|it| {
                    (if inventory::favorites::is_shop_board(it.descriptions[0]) { "Unfavorite" } else { "Favorite" })
                        .to_string()
                })
            } else {
                (s.kind == 0 && s.rarity == inventory::SHOP_LEGENDARY)
                    .then(|| (if s.glow { "Glowing" } else { "Not Glowing" }).to_string())
            },
        ),
        None => (sell, favourite),
    };
    crate::render::set_gear_prompts(sell, favourite, delete);
    // (the boards' "+" tile: "(A) Import", there's nothing to purchase; the suits': a suit made, or one imported)
    let plus = (shop_window_open(fe) && fe.equipment.hovered == Some((List::Items, 0)))
        .then(|| fe.equipment.shop.as_ref().filter(|s| !s.on_buttons))
        .flatten()
        .and_then(|s| match s.kind {
            0 if s.suit_plus && s.suit_top.is_none() => Some("Create/Buy"),
            1 => Some("Import"),
            _ => None,
        });
    crate::render::set_gear_advance(plus);
    let lists = matches!(fe.equipment.state, state::GEAR | state::INVENTORY);
    let suits = favourite_kinds(fe.equipment.category) && lists;
    if !(preview_kinds(fe.equipment.category) && lists) {
        fe.equipment.preview = None;
    }
    if ssx_core::rider_showcase::enabled() {
        // (the highlighted rider's level for sale: its prompt and price placed by the highlighted card)
        let at = fe.equipment.highlight.or_else(|| usize::try_from(fe.equipment.rider_index).ok());
        let offer = showcase::active(fe)
            && at.and_then(|i| fe.equipment.list.get(i)).is_some_and(|u| u.has(flag::LEVEL_PURCHASEABLE));
        ssx_core::rider_showcase::set_level_offer(offer);
        ssx_core::rider_showcase::set_full_list_view(fe.screen == 0x31 && fe.equipment.state == state::INVENTORY);
        // (the favourite suits' stars: which of the gear list's items, and of the full list's (with its highlighted one))
        let stars = |l: &[UiItem]| -> Vec<bool> {
            if suits { l.iter().map(inventory::favorites::is_favourite).collect() } else { Vec::new() }
        };
        let full = fe.equipment.inv.as_ref().map(|i| stars(&i.inventory_list)).unwrap_or_default();
        let highlighted = fe.equipment.hovered.filter(|h| h.0 == List::Inventory).map(|h| h.1);
        // (by the gear grid's cells: View More in its own among them)
        let mut gear = stars(&fe.equipment.list);
        if !gear.is_empty() && fe.equipment.category != 0 && !fe.equipment.expanded {
            gear.insert(view_more_at(gear.len()), false);
        }
        // (the shop's list: its boards' own favourites; nothing else starred)
        if let Some(shop) = fe.equipment.shop.as_ref().filter(|_| shop_window_open(fe)) {
            gear = if shop.kind == 1 {
                // (the "+" tile and the player's own boards first: never starred)
                let own = shop.custom.len() + 1;
                shop.items
                    .iter()
                    .enumerate()
                    .map(|(i, s)| i >= own && inventory::favorites::is_shop_board(s.descriptions[0]))
                    .collect()
            } else {
                Vec::new()
            };
        }
        ssx_core::rider_showcase::set_favourite_cells(gear, full, highlighted);
        // (and their pictures: the full list's items are known by theirs)
        let pictures: Vec<String> = if suits {
            let inv = fe.equipment.inv.as_ref().map(|i| i.inventory_list.as_slice()).unwrap_or_default();
            fe.equipment
                .list
                .iter()
                .chain(inv)
                .filter(|u| inventory::favorites::is_favourite(u))
                .map(|u| u.asset.clone())
                .collect()
        } else {
            Vec::new()
        };
        // (the shop's list: its favourite boards' pictures; nothing else starred)
        let pictures = match fe.equipment.shop.as_ref().filter(|_| shop_window_open(fe)) {
            Some(shop) if shop.kind == 1 => shop
                .items
                .iter()
                .zip(&shop.ui)
                .skip(shop.custom.len() + 1)
                .filter(|(s, _)| inventory::favorites::is_shop_board(s.descriptions[0]))
                .map(|(_, u)| u.asset.clone())
                .collect(),
            Some(_) => Vec::new(),
            None => pictures,
        };
        crate::draw::render::set_favourite_pictures(pictures);
        crate::draw::render::set_full_list_pictures(
            fe.equipment
                .inv
                .as_ref()
                .map(|i| i.inventory_list.iter().map(|u| u.asset.clone()).collect())
                .unwrap_or_default(),
        );
    }
    if fe.equipment.state == state::HINT && env.values.bool(0x216) {
        fe.equipment.state = state::READY;
        fe.publish.extend(
            ["dp_screen_state", "dp_equipment_score", "dp_selected_rider", "dp_equipment_categories"].map(String::from),
        );
    }
    if fe.equipment.state == state::MOVIES && fe.movie.is_none() {
        fe.equipment.state = state::ADVANCE;
        // (the mods' menus only: the black held over the change to the loading screen, faded in from)
        if ssx_core::rider_showcase::enabled() {
            fe.equipment.launch_cover = true;
            fe.fade_message(crate::game::fe::fade::FADE_OUT, 0.0, 0.0);
            fe.fader.dark = true;
        }
        fe.publish.push("dp_screen_state".into());
        launch(fe, env);
    }
    env.values.set_bool(0x67, fe.equipment.state == state::ADVANCE);
}

fn restricted(fe: &FrontEnd) -> bool {
    fe.equipment.inv.as_ref().is_some_and(|i| i.selected_gear.iter().skip(1).any(|u| !u.has(flag::AVAILABLE)))
}

pub fn advance(fe: &mut FrontEnd, env: &mut FeEnv) {
    if restricted(fe) {
        let bad: Vec<String> = fe
            .equipment
            .inv
            .as_ref()
            .map(|i| {
                i.selected_gear
                    .iter()
                    .skip(1)
                    .filter(|u| !u.has(flag::AVAILABLE))
                    .map(|u| format!("{:#010x}/{} flags {:#x}", u.key, u.src, u.flags))
                    .collect()
            })
            .unwrap_or_default();
        fe.note(format!("equipment: restricted gear {bad:?}"));
        env.nav_events.push("equipment_open_gear_restricted".into());
        return;
    }
    if fe.equipment.map.is_none()
        && let Some(body) = low_survival_body(env.loc, env.values, fe.equipment.score)
    {
        env.values.set_str(0x99, body);
        env.nav_events.push("go_to_low_survive_popup".into());
        return;
    }
    advance_confirmed(fe, env);
}

pub const LOW_SURVIVE_NEVER_SHOW: u16 = 0x9E;
pub const SURVIVAL_SCORE: u16 = 0x6C;

pub fn low_survival_body(loc: &mut Localization, values: &UiValues, score: i32) -> Option<String> {
    if values.bool(LOW_SURVIVE_NEVER_SHOW) || score >= 30 {
        return None;
    }
    let percent = loc.percent(i64::from(score));
    Some(loc.format("TXT_EQUIP_LOW_SURVIVAL_BODY", &[&percent]))
}

pub fn advance_confirmed(fe: &mut FrontEnd, env: &mut FeEnv) {
    let drop = fe.equipment.drop;
    if crate::game::fe::progression::pre_launch_movies(fe, drop) {
        fe.note("equipment: pre-launch movies (0x8257D1A8)");
        fe.equipment.state = state::MOVIES;
        return;
    }
    fe.equipment.state = state::ADVANCE;
    fe.publish.push("dp_screen_state".into());
    launch(fe, env);
}

fn launch(fe: &mut FrontEnd, env: &mut FeEnv) {
    fe.note("equipment: game setup, save (FE manager +0xC4)");
    game_setup(fe);
    crate::game::fe::savemgr::fe_manager_save(fe, env);
}

fn game_setup(fe: &mut FrontEnd) {
    use crate::game::fe::savemgr::Listener;
    fe.savemgr.unlisten(Listener::Equipment);
    fe.savemgr.listen(Listener::Equipment);
}

pub fn deactivate(fe: &mut FrontEnd) {
    crate::game::fe::savemgr::owner_destroyed(fe, crate::game::fe::savemgr::Listener::Equipment);
}

pub fn save_ended(fe: &mut FrontEnd, env: &mut FeEnv) {
    fe.savemgr.unlisten(crate::game::fe::savemgr::Listener::Equipment);
    save_state_reset(env);
    env.values.set_int(0x231, 0);
    let map = fe.equipment.map.take();
    if fe.equipment.state == state::ADVANCE {
        fe.note("equipment: the save ended (0x825FAFC8): the launch");
        match map {
            Some((map, event_type)) => crate::game::fe::flow::launch_map_equipped(fe, env, map, event_type),
            None => {
                let drop = fe.equipment.drop;
                crate::game::fe::flow::launch(fe, env, drop, false);
            }
        }
    } else if map.is_some() {
        fe.note("equipment: the save ended (0x825FAFC8): back to the Maps page");
        let main = screens::id::MAIN_MENU;
        fe.go_to_screen_by(env, main, crate::game::fe::ava::maps::OPEN);
    } else {
        fe.note("equipment: the save ended (0x825FAFC8): back");
        crate::game::fe::globe::back_from_equipment(fe, env);
    }
}

fn save_state_reset(env: &mut FeEnv) {
    for id in [0x5F, 0x61, 0x62, 0x60] {
        env.values.set_int(id, 0);
    }
    env.values.set_bool(0x6A, false);
}

fn back_out(fe: &mut FrontEnd, env: &mut FeEnv) {
    save_state_reset(env);
    refund_reserved_fee(fe, env);
    fe.note("equipment: back out, save (FE manager +0xC4)");
    game_setup(fe);
    crate::game::fe::savemgr::fe_manager_save(fe, env);
}

fn refund_reserved_fee(fe: &mut FrontEnd, env: &mut FeEnv) {
    let fee = env.values.int(0x231);
    if fee >= 0 {
        fe.profile.add_credits(i64::from(fee), false);
        let bank = env.values.int(0x93);
        env.values.set_int(0x93, bank.wrapping_add(fee));
    }
    env.values.set_int(0x231, 0);
}

fn preview(fe: &mut FrontEnd, env: &mut FeEnv, item: Option<(u32, u8)>) {
    let mut inv = inv(fe);
    let drop = drop_info(fe);
    let kind = kind_of(fe.equipment.category);
    match item {
        None => {
            let score = inv.survival_score(&fe.career, &fe.profile, drop.as_ref());
            env.values.set_int(0x6C, score);
        }
        Some(entry) => {
            inv.seen(kind, entry);
            if kind == inventory::RIDER {
                inv.rider_bio(&fe.career, &fe.profile, env.loc, entry.0);
            } else if let Some(k) = usize::try_from(kind).ok().filter(|&k| k < 4) {
                let slot = usize::try_from(fe.equipment.slot).unwrap_or(0);
                let saved = inv.equipped[k].get(slot).copied();
                if let Some(e) = inv.equipped[k].get_mut(slot) {
                    *e = entry;
                }
                let score = inv.survival_score(&fe.career, &fe.profile, drop.as_ref());
                if let (Some(s), Some(e)) = (saved, inv.equipped[k].get_mut(slot)) {
                    *e = s;
                }
                env.values.set_int(0x6C, score);
            }
        }
    }
    fe.equipment.inv = Some(inv);
}

fn purchase(fe: &mut FrontEnd, env: &mut FeEnv, list: List, index: usize) {
    let entries = if list == List::Store { &fe.equipment.store } else { &fe.equipment.list };
    let Some(item) = entries.get(index).cloned() else { return };
    let available = item.has(flag::AVAILABLE);
    let affords = ssx_assets::career::switches::current().affords(item.cost, i64::from(env.values.int(0x228)));
    if (!available || item.has(flag::LEVEL_PURCHASEABLE)) && !affords {
        env.nav_events.push("go_to_equip_not_enough_money_popup".into());
        return;
    }
    let state = fe.equipment.state;
    if available || !matches!(state, state::GEAR | state::RIDER) {
        return;
    }
    // (the Custom Event Menus mod: suits, boards, gear and mods held to 96 each)
    let kind_full =
        ssx_core::rider_showcase::enabled() && (1..=4).contains(&fe.equipment.category) && kind_count(fe) >= KIND_LIMIT;
    if state == state::GEAR && (env.values.int(0x64) >= INVENTORY_LIMIT || kind_full) {
        env.nav_events.push("equip_open_inventory_full".into());
        fe.equipment.purchase_result = false;
        fe.publish.push("dp_equipment_purchase_result".into());
        return;
    }
    let kind = kind_of(fe.equipment.category);
    if let Err(e) = purchase_entry(fe, env, kind, (item.key, item.src), item.cost) {
        fe.note(format!("equipment: purchase refused: {e:?}"));
    }
    if state == state::GEAR {
        fe.equipment.purchase_result = true;
        fe.publish.push("dp_equipment_purchase_result".into());
    } else {
        publish_list(fe, "dp_playable_characters");
    }
}

pub(super) fn purchase_entry(
    fe: &mut FrontEnd,
    env: &mut FeEnv,
    kind: i64,
    (key, src): (u32, u8),
    cost: i64,
) -> Result<i64, PurchaseError> {
    let mut inv = inv(fe);
    let new_list = usize::try_from(kind).ok().filter(|&k| k <= inventory::KINDS);
    inv.now_ms = (fe.time * 1000.0) as i64;
    let paid = match (src, new_list) {
        (1, Some(k)) if k < inventory::KINDS => {
            let info = drop_info(fe);
            let ctx = inv.store_context(&fe.career, &fe.profile, info.as_ref());
            let data = inv.data.clone();
            let now = inv.now_ms;
            let purchase = OfferPurchase { kind: k, id: key, clock_s: (fe.time as u32).max(1), now_ms: now };
            fe.profile.buy_offer(&mut inv.store, &data, &ctx, purchase).map(|id| {
                let cem = ssx_core::rider_showcase::enabled();
                // (the Custom Event Menus mod: the key may be a sold item's: nothing of that one's kept for this)
                if cem {
                    ssx_core::board_glow::forget(id, 1);
                }
                // (a board's the rider's who bought it: only in his inventory, not every rider's)
                if cem
                    && k == 1
                    && let Some(g) = fe.profile.generated.get_mut(&id)
                    && g.charlock == 0
                {
                    g.charlock = inv.rider;
                }
                inv.mark_new(k, (id, 1));
                cost
            })
        }
        (1, _) => Err(PurchaseError::Unknown),
        _ => fe.profile.buy_fixed(&inv.catalog, key).inspect(|_| {
            if let Some(k) = new_list {
                inv.mark_new(k, (key, 0));
            }
        }),
    };
    fe.equipment.inv = Some(inv);
    let cost = paid?;
    fe.note(format!("equipment: bought {key:#010x}/{src} for {cost}"));
    let taken = spent(cost);
    let adj = env.values.int(0x93);
    env.values.set_int(0x93, adj.wrapping_sub(i32::try_from(taken).unwrap_or(i32::MAX)));
    after_purchase(fe, env, kind, (key, src));
    Ok(cost)
}

/// What a price takes from the bank: the game's rule switches' (`switches::spent`).
fn spent(cost: i64) -> i64 {
    ssx_assets::career::switches::current().spent(cost)
}

fn after_purchase(fe: &mut FrontEnd, env: &mut FeEnv, kind: i64, bought: (u32, u8)) {
    // (the Custom Event Menus mod: an item really bought (not a cell's "purchased" play seen otherwise, as the list's
    // made again when a rider's level changes): its highlight's border pulses)
    if ssx_core::rider_showcase::enabled() {
        crate::render::purchase_made();
    }
    let mut inv = inv(fe);
    let drop = drop_info(fe);
    let ctx = inv.store_context(&fe.career, &fe.profile, drop.as_ref());
    let before = store_note(&inv, "before the purchase");
    if kind != inventory::RIDER {
        inv.put_bought_first(&fe.career, &fe.profile, env.loc, drop.as_ref(), kind, bought);
    }
    inv.refresh_lists(&fe.career, &fe.profile, env.loc, drop.as_ref(), &ctx, kind);
    let after = [store_note(&inv, "refreshed"), owned_note(&inv, "refreshed")];
    inv.build_selected_gear(&fe.career, &fe.profile, env.loc, drop.as_ref());
    env.values.set_int(0x6C, inv.survival);
    env.values.set_int(0x64, inv.inventory_size);
    let price = inv.record(&fe.career, &fe.profile, env.loc, bought.0, bought.1).map(|r| r.cost);
    fe.equipment.inv = Some(inv);
    fe.note(before);
    for note in after {
        fe.note(note);
    }
    let stat = match kind {
        1 => Some("LifetimeSpentOnBoards"),
        2 => Some("LifetimeSpentOnGear"),
        3 => Some("LifetimeSpentOnBoost"),
        _ => None,
    };
    if let (Some(stat), Some(price)) = (stat, price) {
        let n = u32::try_from(price.max(0)).unwrap_or(u32::MAX);
        fe.profile.add_persistent_stat(stat, n);
        fe.note(format!("equipment: stat {stat} += {n} (0x82491280)"));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LevelPurchase {
    NoEntry,
    NotEnoughMoney,
    NotOffered,
    Buy { rider: u32, level: i64 },
}

pub(super) fn level_purchase(
    list: &[UiItem],
    index: usize,
    bank: i32,
    switches: &ssx_assets::career::switches::RuleSwitches,
) -> LevelPurchase {
    let Some(item) = list.get(index) else { return LevelPurchase::NoEntry };
    let buys_level = item.has(flag::LEVEL_PURCHASEABLE);
    if (!item.has(flag::AVAILABLE) || buys_level) && !switches.affords(item.cost, i64::from(bank)) {
        return LevelPurchase::NotEnoughMoney;
    }
    if !buys_level {
        return LevelPurchase::NotOffered;
    }
    LevelPurchase::Buy { rider: item.key, level: item.level }
}

fn purchase_rider_level(fe: &mut FrontEnd, env: &mut FeEnv, argument: i32) {
    let index = usize::try_from(argument).unwrap_or(usize::MAX);
    fe.equipment.rider_index = argument;
    fe.equipment.pending = Some((List::Items, index));
    let switches = ssx_assets::career::switches::current();
    match level_purchase(&fe.equipment.list, index, env.values.int(0x228), &switches) {
        LevelPurchase::NoEntry => return,
        LevelPurchase::NotEnoughMoney => {
            env.nav_events.push("go_to_equip_not_enough_money_popup".into());
            return;
        }
        LevelPurchase::NotOffered => {}
        LevelPurchase::Buy { rider, level } => rider_purchase_level(fe, env, rider, level),
    }
    publish_list(fe, "dp_playable_characters");
}

fn rider_purchase_level(fe: &mut FrontEnd, env: &mut FeEnv, rider: u32, level: i64) {
    match fe.profile.purchase_rider_level(&fe.rules, rider, level) {
        Ok(price) => {
            if let Some(stats) = fe.profile.riders.get_mut(&rider) {
                ssx_assets::career::profile::update_rider_level(
                    stats,
                    &fe.rules.level_thresholds,
                    &fe.rules.level_prices,
                );
            }
            let taken = spent(price);
            let bank = env.values.int(0x93).wrapping_sub(i32::try_from(taken).unwrap_or(i32::MAX));
            env.values.set_int(0x93, bank);
            fe.note(format!("equipment: rider {rider:#010x} bought level {} for {price}", level.saturating_add(1)));
        }
        Err(e) => fe.note(format!("equipment: rider {rider:#010x} level {level} refused: {e:?}")),
    }
    let mut inv = inv(fe);
    inv.now_ms = (fe.time * 1000.0) as i64;
    let drop = drop_info(fe);
    let ctx = inv.store_context(&fe.career, &fe.profile, drop.as_ref());
    inv.build_lists(&fe.career, &fe.profile, env.loc, drop.as_ref(), &ctx, inventory::RIDER);
    env.values.set_int(0x64, inv.inventory_size);
    fe.equipment.inv = Some(inv);
}

pub(super) fn sell_entry(fe: &mut FrontEnd, env: &mut FeEnv, (key, src): (u32, u8)) -> Option<i64> {
    let mut inv = inv(fe);
    let cost = match src {
        1 => fe.profile.generated.get(&key).map(|g| g.cost),
        _ => inv.catalog.entries.get(&key).filter(|_| fe.profile.owned_items.contains(&key)).map(|e| e.cost),
    };
    let price = cost.map(|c| ssx_assets::career::store::purchase::sell_price(c, inv.data.tables.sell_percent));
    if let Some(p) = price {
        fe.profile.add_credits(p, false);
        let adj = env.values.int(0x93);
        env.values.set_int(0x93, adj.wrapping_add(i32::try_from(p).unwrap_or(i32::MAX)));
        if src == 1 {
            if ssx_core::rider_showcase::enabled() {
                ssx_core::board_glow::forget(key, 1);
            }
            let kind = usize::try_from(fe.profile.generated.get(&key).map_or(-1, |g| g.kind)).unwrap_or(usize::MAX);
            inv.remove_generated(&mut fe.profile, kind, key);
        } else {
            fe.profile.owned_items.remove(&key);
        }
        fe.note(format!("equipment: sold {key:#010x}/{src} for {p}"));
    }
    fe.equipment.inv = Some(inv);
    price
}

pub fn nav_action(fe: &mut FrontEnd, env: &mut FeEnv, name: &str) -> bool {
    match name {
        "sell_confirm" => {
            if let Some((List::Inventory, i)) = fe.equipment.pending.take()
                && let Some(item) = fe.equipment.inventory.get(i).cloned()
            {
                let price = sell_entry(fe, env, (item.key, item.src));
                set_category(fe, env, fe.equipment.category);
                if price.is_some() && ssx_core::rider_showcase::enabled() {
                    wear_another(fe, env, (item.key, item.src));
                }
                fe.equipment.inventory_sold();
                publish_list(fe, "dp_inventory_items");
                fe.publish.push("dp_inventory_items_index".into());
            }
        }
        "advance_to_game" => advance(fe, env),
        "advance_to_game_confirmed" => advance_confirmed(fe, env),
        "never_show_low_survive_again" => env.values.set_bool(LOW_SURVIVE_NEVER_SHOW, true),
        _ => return false,
    }
    true
}

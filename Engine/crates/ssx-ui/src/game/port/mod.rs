#[cfg(feature = "net")]
pub mod chat_prompt;
pub mod feed;
pub mod files;
pub mod flow;
pub mod hub_panel;
pub mod overlay;
pub mod scroll;
#[cfg(feature = "net")]
pub mod session;
pub mod view;

use std::sync::Arc;

use anyhow::{Context, Result, bail};

use crate::author::{BuildLayout, Layout, json};
use crate::avm1::object::{Kind, Object};
use crate::avm1::value::Value;
use crate::avm1::{Ctx, Vm};
use crate::display::Player;
use crate::fs::{FileSource, PackageOrigin};
use crate::library::Library;
use files::ROOT;

macro_rules! port_files {
    ($($path:literal),* $(,)?) => {
        &[$(($path, include_str!(concat!("../../../../../assets/fe/", $path)))),*]
    };
}

pub const FILES: &[(&str, &str)] = port_files![
    "views/ava_keyboard.json",
    // PORT(choice): the hub's rows show the item's name only, 60 px high: its cell plays `components.MainMenuCell`'s
    // title-only frames (`Off->Highlight`, `Highlight`, `Unhighlight`: the bottom line at 53 px, 20 px above the
    // `…Info` set's 73, a row of 60 where the `…Info` row is `DEFAULT_HEIGHT` 80) instead of the `…Info` set the class
    // always plays; its eight rows (round avamenu1: Global Events and RiderNet added) make a panel of
    // 8 · 60 − 7 · 10 + 5 − 14 = 401 px, from y 218 to 619 of 720, all rows shown without scrolling (561 with 80-px
    // rows, past the stage's bottom); the disc has no such menu (its main menu shows a description under each of its
    // items).
    "views/ava_hub.json",
    // PORT(choice): the maps' list is laid out as the disc's track listing (views/activityfeedtracklisting.gfx): a
    // header band (`components.Panel`, 38 high, at (90, 219), the listing's at (90, 183)) with its column labels in DIN
    // Engschrift 20 #1b8299 12 / 7 px in (the listing's header text at (102, 190)); the rows' panel under it at
    // (92, 257), 736 wide; rows of 34 px, their texts DIN Engschrift 20 #c3fdf9 10 / 7 px in (the listing's song rows:
    // 34 apart, the text 7 below the row's top) with the song rows' look (`"look": "listing"`: the glow, the blurred
    // copy and the highlight's tint), each cut at its field's edge as the listing's names are (neither
    // textAutoSize nor an ellipsis there); the highlight 1.75 px above the row, given a height of 50, so its lines sit
    // 3.45 and 36.4 px below the row's top as the listing's bar's (3.45 and 36.5, its own bar sprite: 34-px rows);
    // 9 rows where the listing shows 8, the status line under them inside the panel; the listing's stripes under
    // every other row (`mcListBackgroundContainer`'s shape: 36-px bands of #437e89 at alpha 17, 2 px under the even
    // rows' tops, across the panel; a fifth for the ninth row); the disc's scroll bar at (833, 258), its track 8 px
    // right of the panel's edge as the listing's (edge 897, track 905), 309 = 9 · 34 + 3 long (the listing's 275 =
    // 8 · 34 + 3); a 314-px details panel at (856, 219), its texts 16 px in (the settings rows' label inset); the
    // callouts at (90, 634) as every activity-feed screen's. The screen spans x 90 … 1170 as the RiderNet manual's
    // frame does (views/activityfeedmanual.gfx: its two rules, sprite 34 of 64 px scaled 16.878998 at x 90, end at
    // 1170.3; its panel, sprite 2 of 1 073 px scaled 0.99720764 at x 100, at 1170.0); the columns: the title 306 (the
    // longest title of the port's test packages, 299.3 px), the modes 128 ("Überleben, Freeride", 123.0), the track
    // 274 (the disc's longest mountain • drop, "Whitehorn Mountain • Curnoe's Moustache", 267.5 px in English and
    // German). On 4:3 the manual keeps its frame (wider than the 960-px picture, 160 … 1120) and moves its page by 136;
    // this view is scaled 0.75 about the stage's middle there (90 … 1170 → 227.5 … 1037.5, inside the 226 … 1048 the
    // disc's edge clips reach on 4:3: 90 + 136 and the HUD frame's 1184 − 136); the disc has no such list.
    "views/ava_maps.json",
    // PORT(choice): RiderNet's Events page is laid out as the Maps page (the track listing's frame, its rows, stripes
    // and scroll bar, the 314-px details panel at (856, 219), the callouts at (90, 634), 0.75 on 4:3) on the activity
    // feed's layer, with its title over the header band as the packages' menus have theirs; its columns: the event 150
    // (the longest: a creator's name of 16 bytes, 144.4 px in 146), the mountain and drop 274 (the disc's longest,
    // 267.1 px in 270), the time left and the riders 80 (the headers' longest 65.8 px in 76), the cost 120 (nine digits).
    // The console had no list of events, only the globe.
    "views/ava_events.json",
    // PORT(choice): the events strip over RiderNet's home and friends page (`activityfeedhome`, `activityfeedfriends`,
    // whose movies stay the disc's) is a 294 × 150 panel at (876, 484), on the home 376 wide at x 794 for the chat's
    // key in its prompts (`port::chat_prompt`): its right edge is the manual's (1170), it
    // stands between the home's tiles (they end at y 474) and the prompts' line, and 136 px further left on 4:3 (740) it
    // still clears the friends page's panel (its right edge 604, 740 there). Its prompts are inside it, as the quick
    // chat's: the bar on the prompts' line is the page's own (`mcButtonCalloutBar` at (91, 645)), which in German reaches
    // 788 on 4:3, past the strip's left edge. It takes the bumpers, which those pages leave free: left for
    // the Events page, right for the join (they take A, B, X, Y, the D-pad and the left stick; the dock takes SELECT).
    // A layer shows one view, so it stands on the ride's leaderboard's (depth 9: over the feed and the dock, under the
    // popups), which the disc's navigation loads in the Gameplay HUD state only. The console's pages had neither.
    "views/ava_feedevents.json",
    // PORT(choice): the port's Options list has 12 rows (17 with the network, one more while a package has a menu) and
    // shows 8, where the disc's `SettingsMenu` (5 rows, `MAX_VISIBLE_MENU_ROWS`) places no scroll bar; 8 rows of the
    // menu's 60-px cells, 10 overlapping, make `ListMenu.RedrawPanel`'s panel 8 · 60 − 7 · 10 + 5 − 14 = 401 px high,
    // from y 190 to 591, above the callouts at 634; the bar (`components.ScrollBar`, 16 px wide) is the disc's, 2 px
    // right of the panel as the track listing places its own (views/activityfeedtracklisting.gfx: the bar at x 904
    // beside its panel): x 530 (the menu's x 90 + the rows' 438 + 2), from the panel's top for its height; the menu is
    // set up at the view's `Initialize` and shown at once, where `SettingsMenu` (0x05da…0x09be) hides it until
    // `settings_init` is published and sets it up then (the provider answers that subscription in the same update);
    // the disc's list never scrolls. The rows hold the disc's cell (`components.ListMenuCellLarge`: `mcCell.mcTitle`
    // at x 20, its `txt` at x 2, 394 wide, DIN Mittelschrift 30, no `autoSize`, so a label is cut at x 416 and the
    // highlight follows the label's `textWidth`, at least `mMinTextWidth` 80, `RealignLabel` 0x06a2) and are 438 wide:
    // the title field's 22 … 416 with its left inset of 22 on the right too, where `SettingsMenu` sets `MENU_WIDTH` 350
    // (settingsmenu.gfx 0x0d6a) and a label longer than 328 px runs past its panel (the port's bar would cover it: a
    // package's "Einstellungen der Tonausgabe" is 381 px); every row's label is a page's name (the Player Name row
    // names the setting, `fe::ava::options`), the longest English one about 250 px.
    "views/ava_options.json",
    // PORT(choice): the launcher's page (issue 13) is a screen of the port's own in the frame of the packages' menus: its
    // title, header band with the installed version, rows' panel with the listing's stripes, details panel and callouts,
    // with the same label and value columns; at most four rows, so no scroll bar. The console has no launcher.
    "views/ava_launcher.json",
    // PORT(choice): the packages' menus are a screen of the port's own in the Maps page's frame (the track listing's:
    // a title in DIN Engschrift 30 at (90, 181) with the tabs right of it; the header band at (90, 219) holding the
    // page's subtitle; the rows' panel at (92, 257), 736 wide, 9 rows of 34 px or 5 × 3 tiles of 120 × 100 from the
    // same top, the rows over the listing's stripes; the disc's scroll bar at (833, 258), 309 long, its track 8 px
    // right of the panel's edge as the listing's; a 314 × 378 details panel at (856, 219), to x 1170 as the RiderNet
    // manual's frame; the callouts at (90, 634); scaled 0.75 on 4:3 as the Maps page) with a label column of 376 and a
    // value column of 336 whose focused row shows ‹ › and steps with left / right as the disc's settings rows do; the
    // console has no mods and no such screen.
    "views/ava_modmenu.json",
    "viewmodels/avamodmenu.vm",
    "viewmodels/avamodmenupause.vm",
    "viewmodels/datadefinitions/avamodmenu.dd",
    // PORT(choice): the HUD layout screen (hudlayout1, from PR #166; issue 154) is a view of the port's own over the
    // ride's HUD in the pause (`ava_hudlayout_pause`, the screen layer; its state `AvaHudLayoutPause` shows the HUD
    // with the views of the disc's `HUD` state and the parts' examples): no frame, a 600 × 200 window beside the part
    // being edited, the button guide at the bottom (the pad's glyphs, or the keyboard's and the pointer's keys); its
    // grid and the parts' boxes are drawn by the host (`fe::ava::hud_layout`). The console's HUD has fixed places and no
    // setting.
    "views/ava_hudlayout.json",
    "viewmodels/avahudlayout.vm",
    "viewmodels/avahudlayoutpause.vm",
    "viewmodels/datadefinitions/avahudlayout.dd",
    // PORT(choice): the pause menu's Mods item is the action of a provider the port adds to the disc's `pausemenu`
    // view model (`avamodspause`, `viewmodels/extensions.json`); the console's pause menu has no such item.
    "viewmodels/datadefinitions/avamodspause.dd",
    // PORT(choice): the pause menu's Photo item is the action of a second provider the port adds to the disc's
    // `pausemenu` view model (`avaphotopause`, `viewmodels/extensions.json`; round modcam1); the console's pause menu
    // has no camera.
    "viewmodels/datadefinitions/avaphotopause.dd",
    "viewmodels/datadefinitions/avascreenback.dd",
    // PORT(choice): the prompt is a view of the port's own over the quit's loading screen (`ava_quitback`, no
    // provider, loaded by the overlay's root region `avaquitback` on `ava_quitback_enable` while the way out listens):
    // one callout, the disc's back glyph with `TXT_BACK`, at (1080, 544), right of the picture and 11 px above the Pro
    // Tip band (`equipmentloading.gfx`: the band from y 583 across the stage holds the bottom left where the port's
    // screens put their callouts, (90, 634); the tips' texts and controls reach y 560 on the left; the busy icon's
    // "Loading" stands in the band's right end), moved 136 px left on 4:3 as the disc's right-hand clips; on the
    // layer of the NIS prompt (`LAYER_HUD_NISPROMPT`, below the popups'), which the quit staging's own entry turns off
    // (`invoke(nisprompt_disable)`) and only a level's HUD uses; a layer holds one view. The loading screen has no
    // prompt of its own (`equipmentloading.gfx` names no callout bar), and the console no way out there.
    "views/ava_quitback.json",
    // PORT(choice): the drop screen's "Share Event" is a view of the port's own over the disc's `globaldrop`: one
    // callout, the left bumper, at (96, 594), a row above that screen's own bar (y 634: the credit pack, the gamer
    // card), on the layer of the ride's boost notification, which no menu uses. The console had no links.
    "views/ava_shareevent.json",
    "viewmodels/avaquitback.vm",
    "popups/ava_mods_confirm.pop",
    "popups/ava_mods_message.pop",
    // PORT(choice): what a newly found package may do is told once on the Project Avalanche menu in a one-button
    // message (title Mods, the host's text, OK; raised as the nav event `ava_mods_notice`, closed by
    // `ava_mods_notice_ok`), never in the way of the menu; the console has no mods.
    "popups/ava_mods_notice.pop",
    "viewmodels/avakeyboard.vm",
    "viewmodels/avahub.vm",
    "viewmodels/avamaps.vm",
    "viewmodels/avaevents.vm",
    "viewmodels/avafeedevents.vm",
    "viewmodels/avashareevent.vm",
    "viewmodels/avacredits.vm",
    "viewmodels/avaoptions.vm",
    "viewmodels/avalauncher.vm",
    "viewmodels/avaoptionspage.vm",
    "viewmodels/avaoptionsgame.vm",
    "viewmodels/avaoptionscalibration.vm",
    "viewmodels/extensions.json",
    "viewmodels/datadefinitions/avakeyboard.dd",
    "viewmodels/datadefinitions/avahub.dd",
    "viewmodels/datadefinitions/avamaps.dd",
    "viewmodels/datadefinitions/avaevents.dd",
    "viewmodels/datadefinitions/avafeedevents.dd",
    "viewmodels/datadefinitions/avashareevent.dd",
    "viewmodels/datadefinitions/avamainmenu.dd",
    "viewmodels/datadefinitions/avacredits.dd",
    "viewmodels/datadefinitions/avaoptions.dd",
    "viewmodels/datadefinitions/avalauncher.dd",
    "nav/overlay.json",
    "popups/ava_exit.pop",
    "popups/ava_options_reset.pop",
    "popups/ava_launcher_confirm.pop",
    "popups/ava_net_message.pop",
    "popups/ava_maps_message.pop",
    "popups/ava_level_lost.pop",
    "popups/ava_settings_broken.pop",
    "popups/ava_settings_newer.pop",
    "popups/ava_hud_settings_broken.pop",
    "popups/ava_hud_settings_newer.pop",
    // PORT(choice): signing in to RiderNet from the game (round rnglue1): the offline gate's prompt (title RiderNet, the
    // port's words, the disc's `TXT_SIGN_IN` and `TXT_CANCEL`), the wait (the port's words, `TXT_CANCEL`) and the
    // message of a sign-in that did not finish (the port's words, `TXT_OK`), raised on the main menu's state
    // (`nav/overlay.json`'s `MainMenu` transitions); in every language the port's English words, as every port popup
    // has them. The console's gate (`fe_online_user_required_gate.pop`) asked for an Xbox Live account and had one OK.
    "popups/ava_ridernet_signin.pop",
    "popups/ava_ridernet_wait.pop",
    "popups/ava_ridernet_message.pop",
    // PORT(choice): a suspended RiderNet account's popup (round rnmod1): title RiderNet, the disc's
    // `TXT_ONLINE_ACCOUNT_BANNED` with the staff's reason and the suspension's end (the port's English words), the
    // disc's `TXT_OK`; raised on `main` (`nav/overlay.json`: over any screen, as the login that the service refused
    // can run from the boot, the main menu or the reconnect route). The console's `loginerror` screen showed the disc's
    // text alone with one row.
    "popups/ava_ridernet_account.pop",
    // PORT(choice): RiderNet's friends on the friends screen (round rnfriends2) and the wall menu (rnwall1): a card per
    // player (a friend: Remove; a received request: Accept, Decline; a sent request: Withdraw; any other player: the
    // disc's `TXT_SEND_FRIEND_REQUEST`; each with the disc's `TXT_BACK`) and the outcome's message (`TXT_OK`), title
    // "SSX Rivals", raised on `ActivityFeedEnabled` (`nav/overlay.json`: the parallel state above the friends page and
    // the wall menus, so one popup comes up), the port's English words in every language. The console showed Xbox
    // Live's gamer card and friend request UI (0x82385650 → op 0x824A5410).
    "popups/ava_friends_card_friend.pop",
    "popups/ava_friends_card_pending.pop",
    "popups/ava_friends_card_sent.pop",
    "popups/ava_friends_card_potential.pop",
    "popups/ava_friends_message.pop",
    // PORT(choice): a ride in a custom event the service withdrew ends with the port's message (round rnwithdrawtell1):
    // title and body the port's English words in every language (`TXT_AVA_EVENT_REMOVED_TITLE`,
    // `TXT_AVA_EVENT_REMOVED`), the disc's `TXT_OK`, raised on `Gameplay` over every popup (`nav/overlay.json`), its OK
    // the gameplay's quit for a disconnection. The console had no withdrawal.
    "popups/ava_event_removed.pop",
    // PORT(choice): joining a live event from outside its screens and sharing one (round rnjoin1): the question before a
    // run or a server is left (No by default) and the messages, title the disc's "Global Events", bodies the port's
    // words, raised on `main`. The console joined events from its own screens alone.
    "popups/ava_join_confirm.pop",
    "popups/ava_join_message.pop",
    "strings/eng_us.json",
    // PORT(choice): the port's texts are English in every language but where a language's own file words one: the
    // fourth size of a custom event, Public (`TXT_AVA_PUBLIC`), stands in the disc's create screen among its translated
    // options, RiderNet's Events page and strip among the disc's translated pages, and RiderNet's chat
    // (`TXT_AVA_RNCHAT_*`) with the quick lines, which each game shows in its own language, on the disc's translated
    // event screens and HUD, so each of the disc's six languages has their words. The disc has no such texts.
    "strings/fre_fr.json",
    "strings/ger_de.json",
    "strings/spa_es.json",
    "strings/ita_it.json",
    "strings/jpn_jp.json",
    "credits.json",
    "third_party.json",
];

#[cfg(feature = "net")]
pub const NET_FILES: &[(&str, &str)] = port_files![
    // PORT(choice): the server browser's list is laid out as the maps' (the track listing's frame: the header band at
    // (90, 219), the rows' panel at (92, 257), 736 wide, rows of 34 px in DIN Engschrift 20 cut at their field's edge,
    // the listing's stripes under every other row, the disc's scroll bar with the listing's clearance (its track 8 px
    // right of the panel's edge); a 314-px details panel at (856, 219), to x 1170 as the RiderNet manual's frame; the
    // callouts at (90, 634); scaled 0.75 on 4:3 as the Maps page) with 7 rows, 241 = 7 · 34 + 3 long, so that the
    // status line and the ping's help sit inside the panel under them; the columns: the name 220 (the fake list's
    // longest, "Backcountry Trick Masters 9999", 199.8 px; a name has at most 40 characters), the mode 78 (the
    // German header "Spielmodus", 72.6), the mountain • drop 274 (the disc's longest, 267.5); the tab line between the
    // bumpers' `components.ButtonCallout` glyphs at (90, 188) and (798, 188); the download a join needs is the
    // details' resources line; the disc has no such list.
    "views/ava_browser.json",
    "viewmodels/avaserverbrowser.vm",
    "viewmodels/avabrowserfilters.vm",
    "viewmodels/datadefinitions/avaserverbrowser.dd",
    "viewmodels/datadefinitions/avabrowserfilters.dd",
    "nav/overlay_net.json",
    "popups/ava_connecting.pop",
    "popups/ava_downloading.pop",
    "popups/ava_browser_message.pop",
    "popups/ava_link_confirm.pop",
    "popups/ava_options_message.pop",
    "popups/ava_name_refused.pop",
    "popups/ava_name_settings_broken.pop",
    "popups/ava_name_settings_newer.pop",
    // PORT(choice): the Players screen's list is laid out in the track listing's frame (a header band at (90, 219),
    // the rows' panel at (92, 257), 826 wide, 8 rows of 34 px as the listing's over its 4 stripes, DIN Engschrift 20;
    // the disc's scroll bar at (923, 258), its track 8 px right of the panel's edge, 275 = 8 · 34 + 3 long as the
    // listing's; the note and the ping's help
    // inside the panel under the rows; the callouts at (90, 634); moved by 136 on 4:3, none scaled); its Name column
    // shrinks a name that does not fit as the disc's leaderboards shrink a gamertag beside the score
    // (views/exploredrop.gfx 0x5c33 and socialbillboardexplore.gfx: `txtName.textAutoSize = "shrink"`), the other
    // columns cut at their field's edge; the disc has no such list.
    "views/ava_players.json",
    "views/ava_chat.json",
    "views/ava_chat_entry.json",
    "views/ava_quickchat.json",
    "viewmodels/avaplayers.vm",
    "viewmodels/avachat.vm",
    "viewmodels/avachatentry.vm",
    "viewmodels/avaquickchat.vm",
    "viewmodels/datadefinitions/avaplayers.dd",
    "viewmodels/datadefinitions/avachat.dd",
    "viewmodels/datadefinitions/avaquickchat.dd",
    "viewmodels/datadefinitions/avapausemenu.dd",
    "viewmodels/extensions_net.json",
    "popups/ava_leave_server.pop",
];
#[cfg(not(feature = "net"))]
pub const NET_FILES: &[(&str, &str)] = &[];

pub fn all_files() -> impl Iterator<Item = &'static (&'static str, &'static str)> {
    FILES.iter().chain(NET_FILES.iter())
}

pub const OPENERS: &[(&str, &str)] = &[
    ("keyboard", "ava_keyboard_open"),
    ("credits", "go_to_ava_credits"),
    ("options", "go_to_ava_options"),
    ("maps", crate::game::fe::ava::maps::OPEN),
];

pub const OPEN_FROM: &str = "AvaHub";

pub const MAX_FILE: usize = 256 * 1024;

#[derive(Default)]
pub struct PortFe {
    pub layouts: Vec<Layout>,
    pub strings: Vec<(String, String)>,
    pub registered: bool,
    pub open: Option<String>,
    pub log: Vec<String>,
}

impl PortFe {
    pub fn new(open: Option<&str>) -> Result<PortFe> {
        let open = match open {
            Some(name) => {
                Some(OPENERS.iter().find(|(n, _)| *n == name).map(|(_, e)| e.to_string()).with_context(|| {
                    format!("--open-view {name}: one of {:?}", OPENERS.iter().map(|o| o.0).collect::<Vec<_>>())
                })?)
            }
            None => None,
        };
        Ok(PortFe { open, ..Default::default() })
    }
}

pub fn read_text(files: &dyn FileSource, path: &str) -> Result<String> {
    let data = files.read(path).with_context(|| format!("{path} not found"))?;
    if data.len() > MAX_FILE {
        bail!("{path}: {} bytes, at most {MAX_FILE}", data.len());
    }
    String::from_utf8(data).with_context(|| format!("{path}: not UTF-8"))
}

fn stem<'a>(path: &'a str, extension: &str) -> Result<&'a str> {
    let name = path.rsplit('/').next().and_then(|f| f.strip_suffix(extension)).unwrap_or_default();
    if name.is_empty() || !name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_') {
        bail!("{path}: the name must be lower-case letters, digits and `_`");
    }
    Ok(name)
}

pub fn parse_strings(path: &str, text: &str) -> Result<Vec<(String, String)>> {
    let root = json::parse(text, &crate::author::limits::JSON)
        .map_err(|e| anyhow::anyhow!("{path}: {}: {}", e.pos, e.message))?;
    let json::Value::Object(members) = root.value else { bail!("{path}: not an object") };
    let mut out = Vec::new();
    for (k, v) in members {
        let ok = k.name.strip_prefix("TXT_AVA_").is_some_and(|r| {
            !r.is_empty() && r.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
        });
        if !ok {
            bail!("{path}: {}: {:?} is not a TXT_AVA_ key", k.pos, k.name);
        }
        let json::Value::String(s) = v.value else { bail!("{path}: {}: {:?} is not a string", v.pos, k.name) };
        out.push((k.name, s));
    }
    Ok(out)
}

pub fn builtin_strings() -> Result<Vec<(String, String)>> {
    let path = format!("{ROOT}strings/eng_us.json");
    parse_strings(&path, &read_text(&files::PortFiles, &path)?)
}

pub fn builtin_strings_in(language: crate::game::loc::Language) -> Result<Vec<(String, String)>> {
    let english = builtin_strings()?;
    if language == crate::game::loc::Language::English {
        return Ok(english);
    }
    let path = format!("{ROOT}strings/{}.json", language.file());
    let mut own = parse_strings(&path, &read_text(&files::PortFiles, &path)?)?;
    let named: std::collections::HashSet<String> = own.iter().map(|(key, _)| key.clone()).collect();
    own.extend(english.into_iter().filter(|(key, _)| !named.contains(key)));
    Ok(own)
}

pub fn parse_extensions(path: &str, text: &str) -> Result<Vec<(String, Vec<String>)>> {
    let root = json::parse(text, &crate::author::limits::JSON)
        .map_err(|e| anyhow::anyhow!("{path}: {}: {}", e.pos, e.message))?;
    let members = |n: &json::Node, allowed: &[&str]| -> Result<Vec<(String, json::Node)>> {
        let json::Value::Object(m) = &n.value else { bail!("{path}: {}: not an object", n.pos) };
        if let Some((k, _)) = m.iter().find(|(k, _)| !allowed.contains(&k.name.as_str())) {
            bail!("{path}: {}: unknown member `{}`", k.pos, k.name);
        }
        Ok(m.iter().map(|(k, v)| (k.name.clone(), v.clone())).collect())
    };
    let get = |m: &[(String, json::Node)], k: &str| m.iter().find(|(n, _)| n == k).map(|(_, v)| v.value.clone());
    let name = |v: Option<json::Value>, what: &str| -> Result<String> {
        match v {
            Some(json::Value::String(s))
                if !s.is_empty()
                    && s.len() <= 64
                    && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_') =>
            {
                Ok(s)
            }
            _ => bail!("{path}: `{what}` must be a name of lower-case letters, digits and `_`"),
        }
    };
    let top = members(&root, &["format", "extend"])?;
    if get(&top, "format") != Some(json::Value::Number(1.0)) {
        bail!("{path}: `format` must be 1");
    }
    let Some(json::Value::Array(list)) = get(&top, "extend") else { bail!("{path}: `extend` must be an array") };
    let mut out = Vec::new();
    for e in &list {
        let m = members(e, &["view_model", "providers"])?;
        let vm = name(get(&m, "view_model"), "view_model")?;
        let Some(json::Value::Array(ps)) = get(&m, "providers") else { bail!("{path}: `providers` must be an array") };
        let ps = ps.into_iter().map(|p| name(Some(p.value), "providers")).collect::<Result<Vec<_>>>()?;
        out.push((vm, ps));
    }
    Ok(out)
}

impl crate::game::GameUi {
    pub fn enable_port_fe(&mut self, files: &dyn FileSource, mut port: PortFe) -> Result<()> {
        if self.nav.started() {
            bail!("the port's front-end layer must be enabled before the nav starts");
        }
        let Some(fe) = self.fe.as_mut() else { bail!("the port's front-end layer needs the front end") };
        for path in files.list(&format!("{ROOT}viewmodels/datadefinitions/"), "dd") {
            let text = read_text(files, &path)?;
            self.store.add_definition(stem(&path, ".dd")?, &text).with_context(|| format!("port file {path}"))?;
        }
        for path in files.list(&format!("{ROOT}viewmodels/"), "vm") {
            let text = read_text(files, &path)?;
            self.store.add_view_model(stem(&path, ".vm")?, &text).with_context(|| format!("port file {path}"))?;
        }
        for path in [format!("{ROOT}viewmodels/extensions.json"), format!("{ROOT}viewmodels/extensions_net.json")] {
            if path.ends_with("_net.json") && !files.exists(&path) {
                continue;
            }
            for (vm, providers) in parse_extensions(&path, &read_text(files, &path)?)? {
                for p in providers {
                    self.store.extend_view_model(&vm, &p).with_context(|| format!("port file {path}"))?;
                    fe.flow.extensions.push((vm.clone(), p));
                }
            }
        }
        for path in files.list(&format!("{ROOT}popups/"), "pop") {
            let text = read_text(files, &path)?;
            let def = crate::game::fe::popup::parse(stem(&path, ".pop")?, &text)
                .with_context(|| format!("port file {path}: not a popup"))?;
            fe.popups.add(def).with_context(|| format!("port file {path}"))?;
        }
        let data = files
            .read(crate::game::nav::Nav::PATH)
            .with_context(|| format!("{} not found", crate::game::nav::Nav::PATH))?;
        let chart: serde_json::Value = serde_json::from_slice(&data).context("parsing ssxgame.nav")?;
        let overlay = overlay::Overlay::parse(&read_text(files, &format!("{ROOT}nav/overlay.json"))?)?;
        let mut chart = overlay.apply(&chart)?;
        let net = format!("{ROOT}nav/overlay_net.json");
        if files.exists(&net) {
            chart = overlay::Overlay::parse(&read_text(files, &net)?)?.apply(&chart)?;
        }
        self.nav = crate::game::nav::Nav::from_json(&chart)?;
        let path = format!("{ROOT}strings/eng_us.json");
        port.strings = parse_strings(&path, &read_text(files, &path)?)?;
        for (key, text) in &builtin_strings_in(self.loc.language)? {
            self.loc.add_port_string(key, text)?;
        }
        for (key, text) in &port.strings {
            self.loc.add_port_string(key, text)?;
        }
        for line in super::apply_package_strings(files, &mut self.loc) {
            self.stats.content_notices.push(line);
        }
        let path = format!("{ROOT}credits.json");
        fe.ava.credits = crate::game::fe::ava::credits::sections(&read_text(files, &path)?)?;
        let path = format!("{ROOT}third_party.json");
        fe.ava.third_party = crate::game::fe::ava::credits::third_party(&read_text(files, &path)?)?;
        for path in files.list(&format!("{ROOT}views/"), "json") {
            port.layouts.push(Layout::parse(&path, &read_text(files, &path)?).map_err(anyhow::Error::msg)?);
        }
        fe.ava.hub.on = true;
        crate::game::fe::ava::intro::turn_on(fe, &mut self.values);
        self.port = Some(port);
        Ok(())
    }

    pub(crate) fn port_register(&mut self, vm: &mut Vm, lib: &mut Library, player: &mut Player) {
        let Some(port) = self.port.as_mut() else { return };
        if port.registered {
            return;
        }
        let Some(handler) = self.handler.clone() else { return };
        port.registered = true;
        let Some(app) = handler.strip_suffix(".mFrameworkEventHandler").map(str::to_string) else {
            port.log.push(format!("the framework's handler {handler} is not the Application's"));
            return;
        };
        let mut log = Vec::new();
        let layouts = port.layouts.clone();
        let keys: Vec<String> = port.strings.iter().map(|(k, _)| k.clone()).collect();
        let credits = self.fe.as_ref().map(|f| f.ava.credits.clone()).unwrap_or_default();
        log.extend(glyph_problems(lib, &mut self.loc, &keys, &credits));
        if let Err(e) = install_classes(&mut vm.ctx(lib, player)) {
            log.push(format!("Avalanche classes: {e:#}"));
            if let Some(port) = self.port.as_mut() {
                port.log.extend(log);
            }
            return;
        }
        for l in &layouts {
            match register_view(vm, lib, player, &app, l, None) {
                Ok(()) => log.push(format!(
                    "view {} registered ({} on {})",
                    l.view,
                    crate::author::movie_url(&l.view),
                    l.layer
                )),
                Err(e) => log.push(format!("view {}: {e:#}", l.view)),
            }
        }
        if let Some(fe) = self.fe.as_mut() {
            fe.ava.keyboard.glyphs = keyboard_glyphs(lib, &layouts);
            let all = lib
                .font_library()
                .values()
                .chain(lib.disc_fallback())
                .flat_map(|f| f.codes.iter().filter_map(|&c| char::from_u32(u32::from(c))));
            fe.ava.glyphs = Some(all.collect());
        }
        if let Some(port) = self.port.as_mut() {
            port.log.extend(log);
        }
    }

    pub fn text_focused(&self) -> bool {
        self.fe.as_ref().is_some_and(|f| f.ava.keyboard.active)
    }

    pub fn text_input(&mut self, input: crate::game::fe::ava::keyboard::TextInput) {
        self.fe_call(|fe, env| crate::game::fe::ava::keyboard::text_input(fe, env, input));
    }

    pub fn request_text(&mut self, req: crate::game::fe::ava::keyboard::TextRequest) -> Result<()> {
        if self.port.is_none() {
            bail!("the on-screen keyboard is the port's front-end layer's (off with the classic front end)");
        }
        let mut out = Ok(());
        self.fe_call(|fe, env| out = crate::game::fe::ava::keyboard::request(fe, env, req));
        out.map_err(anyhow::Error::msg)
    }

    #[cfg(feature = "net")]
    pub fn take_net_requests(&mut self) -> Vec<crate::game::fe::ava::browser::NetRequest> {
        self.fe.as_mut().map(|f| std::mem::take(&mut f.ava.browser.requests)).unwrap_or_default()
    }

    #[cfg(feature = "net")]
    pub fn net_progress(&mut self, p: crate::game::fe::ava::browser::NetProgress) {
        self.fe_call(|fe, env| crate::game::fe::ava::browser::connect::progress(fe, env, p));
    }

    #[cfg(feature = "net")]
    pub fn open_link(&mut self, address: ssx_net_join::browse::ServerAddress) {
        if let Some(fe) = self.fe.as_mut() {
            fe.ava.browser.enter_fresh();
            crate::game::fe::ava::browser::connect::open_link(fe, address);
        }
    }

    pub fn chat_open(&mut self, quick: bool) -> bool {
        #[cfg(feature = "net")]
        {
            let mut opened = false;
            self.fe_call(|fe, env| {
                use crate::game::fe::ava::session::chat;
                chat::key_of(fe, quick);
                let line = fe.ava.options.kept.chat.typing == crate::game::fe::ava::chat_settings::Typing::PcKeyboard;
                opened = if quick { chat::open_quick(fe, env) } else { chat::open_text(fe, env, line) };
            });
            opened
        }
        #[cfg(not(feature = "net"))]
        {
            let _ = quick;
            false
        }
    }

    pub fn chat_join(&mut self, pad: bool) -> bool {
        #[cfg(feature = "net")]
        {
            let mut joined = false;
            self.fe_call(|fe, env| {
                use crate::game::fe::ava::session::chat;
                joined = chat::cards::join_offered(fe, env);
                if joined {
                    chat::key_of(fe, pad);
                }
            });
            joined
        }
        #[cfg(not(feature = "net"))]
        {
            let _ = pad;
            false
        }
    }

    pub(in crate::game) fn chat_clips(&self) -> [Option<crate::display::InstanceId>; 2] {
        #[cfg(feature = "net")]
        return self.chat_prompt.clips();
        #[cfg(not(feature = "net"))]
        [None; 2]
    }

    #[cfg(feature = "net")]
    pub fn chat_pad_key(
        &mut self,
        dpad_taken: bool,
        before_start: bool,
    ) -> crate::game::fe::ava::session::chat::PadKey {
        let Some(fe) = self.fe.as_mut() else { return Default::default() };
        let chat = &mut fe.ava.session.chat;
        chat.dirty |= chat.waiting != before_start;
        (chat.dpad_taken, chat.waiting) = (dpad_taken, before_start);
        chat.pad_key()
    }

    pub fn chat_held(&self) -> bool {
        #[cfg(feature = "net")]
        return self.fe.as_ref().is_some_and(crate::game::fe::ava::session::chat::held);
        #[cfg(not(feature = "net"))]
        false
    }

    pub fn browser_active(&self) -> bool {
        #[cfg(feature = "net")]
        return self.fe.as_ref().is_some_and(|f| f.ava.browser.active);
        #[cfg(not(feature = "net"))]
        false
    }

    pub fn take_text_results(&mut self) -> Vec<crate::game::fe::ava::keyboard::TextResult> {
        self.fe.as_mut().map(|f| f.ava.keyboard.take_host()).unwrap_or_default()
    }

    pub(crate) fn port_open(&mut self) {
        #[cfg(feature = "net")]
        if self.fe.as_ref().is_some_and(|f| f.ava.profile.waiting() || f.ava.options.refused.is_some()) {
            let options_up = self.nav.is_active("AvaOptions") || self.nav.is_active("AvaOptionsPage");
            self.fe_call(|fe, env| crate::game::fe::ava::profile::renamed(fe, env, options_up));
        }
        let ready = self.nav.is_active(OPEN_FROM) && !self.views_loading();
        #[cfg(feature = "net")]
        if self.name_prompt_step(ready) {
            return;
        }
        let Some(port) = self.port.as_mut() else { return };
        if !ready || !port.registered {
            return;
        }
        if let Some(event) = port.open.take() {
            port.log.push(format!("--open-view: {event}"));
            self.nav.raise(&event);
        }
    }
}

fn install_classes(cx: &mut Ctx) -> Result<()> {
    let view_proto = view::global_path(cx, "ux.view.View.prototype");
    let fe_view_proto = view::global_path(cx, "ssx.FEView.prototype");
    let feed_view_proto = view::global_path(cx, "ssx.FEActivityFeedView.prototype");
    let cell_proto = view::global_path(cx, "ux.view.component.Cell.prototype");
    let grid_cell = view::global_path(cx, "components.IGridMenuCell");
    let (Some(view_proto), Some(fe_view_proto), Some(feed_view_proto), Some(cell_proto), Some(grid_cell)) = (
        view_proto.as_object(),
        fe_view_proto.as_object(),
        feed_view_proto.as_object(),
        cell_proto.as_object(),
        grid_cell.as_object(),
    ) else {
        bail!(
            "the framework's classes are missing (ux.view.View, ssx.FEView, ssx.FEActivityFeedView, \
             ux.view.component.Cell, components.IGridMenuCell)"
        );
    };
    let pkg = cx.new_object();
    let classes = [
        ("View", view_proto, view::VIEW_METHODS, view::view_ctor as crate::avm1::object::NativeFn),
        ("FEView", fe_view_proto, view::VIEW_METHODS, view::view_ctor),
        ("ActivityFeedView", feed_view_proto, view::VIEW_METHODS, view::view_ctor),
        ("Cell", cell_proto, view::CELL_METHODS, view::cell_ctor),
    ];
    for (name, base, methods, ctor) in classes {
        let proto = cx.vm.heap.alloc(Object::new(Value::Object(base), Kind::Plain));
        for (m, f) in methods {
            let fun = cx.new_native(*f);
            view::hidden(cx, proto, m, Value::Object(fun));
        }
        if name == "Cell"
            && let Some(o) = cx.vm.heap.get_mut(proto)
        {
            o.interfaces.push(grid_cell);
        }
        let c = cx.new_native(ctor);
        view::hidden(cx, c, "prototype", Value::Object(proto));
        view::hidden(cx, proto, "constructor", Value::Object(c));
        view::hidden(cx, pkg, name, Value::Object(c));
    }
    let global = cx.vm.global;
    view::hidden(cx, global, "Avalanche", Value::Object(pkg));
    Ok(())
}

fn register_view(
    vm: &mut Vm,
    lib: &mut Library,
    player: &mut Player,
    app: &str,
    l: &Layout,
    origin: Option<PackageOrigin>,
) -> Result<()> {
    let map = format!("{app}.mNavigator.mViewMapReference");
    if vm.get_path(lib, player, &map).is_none() {
        bail!("no ViewMap at {map}");
    }
    let ids: Vec<(&str, &str)> = std::iter::once((l.view.as_str(), l.layer))
        .chain(l.also.iter().map(|(id, layer)| (id.as_str(), *layer)))
        .collect();
    for (id, _) in &ids {
        let taken = vm.invoke(lib, player, &format!("{map}.GetViewById"), &[Value::str(id)]);
        if taken.is_some_and(|v| !v.is_nullish()) {
            bail!("the ViewMap has a view {id}");
        }
    }
    l.movie(lib).map_err(anyhow::Error::msg)?;
    let layout = l.clone();
    lib.add_builder(
        &crate::author::movie_url(&l.view),
        Arc::new(move |lib| layout.build(lib, origin.clone()).map_err(anyhow::Error::msg)),
    )?;
    let view_base = match l.logic.base {
        crate::author::Base::View => "View",
        crate::author::Base::FeView => "FEView",
        crate::author::Base::ActivityFeedView => "ActivityFeedView",
    };
    let classes: Vec<(String, Arc<dyn std::any::Any + Send + Sync>, &str)> = l
        .symbols
        .iter()
        .filter_map(|s| {
            if s.name == l.view_symbol {
                Some((
                    s.name.clone(),
                    Arc::new(view::ViewClass { logic: l.logic.clone(), movie: crate::author::movie_path(&l.view) })
                        as Arc<_>,
                    view_base,
                ))
            } else {
                s.cell
                    .as_ref()
                    .map(|c| (s.name.clone(), Arc::new(view::CellClass { def: c.clone() }) as Arc<_>, "Cell"))
            }
        })
        .collect();
    for (export, data, base) in classes {
        if vm.classes.contains_key(export.as_str()) {
            bail!("a class is registered as {export}");
        }
        let mut cx = vm.ctx(lib, player);
        let base_proto = view::global_path(&mut cx, &format!("Avalanche.{base}.prototype"));
        let Some(base_proto) = base_proto.as_object() else { bail!("Avalanche.{base} is missing") };
        let proto = cx.vm.heap.alloc(Object::new(Value::Object(base_proto), Kind::Plain));
        let f = if base == "Cell" { view::cell_ctor as crate::avm1::object::NativeFn } else { view::view_ctor };
        let ctor = cx.new_native(f);
        view::hidden(&mut cx, ctor, "prototype", Value::Object(proto));
        view::hidden(&mut cx, proto, "constructor", Value::Object(ctor));
        cx.vm.class_data.insert(proto, data);
        let ok = vm.invoke(lib, player, "_global.Object.registerClass", &[Value::str(&export), Value::Object(ctor)]);
        if !matches!(ok, Some(Value::Bool(true))) {
            bail!("Object.registerClass({export}) failed");
        }
    }
    let url = Value::str(&crate::author::movie_url(&l.view));
    for (id, layer) in ids {
        let layer = vm.get_path(lib, player, &format!("_global.ViewMap.{layer}")).context("the layer's constant")?;
        vm.invoke(lib, player, &format!("{map}.AddToViewMap"), &[Value::str(id), layer, url.clone()])
            .context("AddToViewMap")?;
    }
    Ok(())
}

fn glyph_problems(
    lib: &Library,
    loc: &mut crate::game::loc::Localization,
    keys: &[String],
    credits: &[crate::game::fe::ava::credits::Section],
) -> Vec<String> {
    let fonts: Vec<_> = lib.font_library().values().cloned().collect();
    let mut out = Vec::new();
    let drawn = |c: char| fonts.iter().any(|f| crate::author::has_glyph(f, c));
    for key in keys {
        let text = loc.text(key);
        if let Some(c) = text.chars().find(|&c| !drawn(c)) {
            out.push(format!("{key}: no font of the library draws {c:?}"));
        }
    }
    for s in credits {
        for (name, by) in &s.entries {
            if let Some(c) = name.chars().chain(by.chars()).find(|&c| !drawn(c)) {
                out.push(format!("credits {name} - {by}: no font of the library draws {c:?}"));
            }
        }
    }
    out
}

fn keyboard_glyphs(lib: &Library, layouts: &[Layout]) -> Option<std::collections::BTreeSet<char>> {
    let l = layouts.iter().find(|l| l.view == "ava_keyboard")?;
    let binding = l.logic.texts.iter().find(|t| t.data == "ava_keyboard" && t.field == "text")?;
    let crate::author::ChildKind::Text(t) = &l.resolve_path(&binding.target)?.kind else { return None };
    let font = lib.font_library().get(&t.font)?;
    Some(font.codes.iter().filter_map(|&c| char::from_u32(u32::from(c))).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_port_files_read_strictly() {
        let ext =
            parse_extensions("e", r#"{"format": 1, "extend": [{"view_model": "mainmenu", "providers": ["a_b"]}]}"#);
        assert_eq!(ext.unwrap(), [("mainmenu".to_string(), vec!["a_b".to_string()])]);
        for bad in [
            r#"{"format": 2, "extend": []}"#,
            r#"{"format": 1, "extend": [], "x": 1}"#,
            r#"{"format": 1, "extend": [{"view_model": "Main", "providers": []}]}"#,
            r#"{"format": 1, "extend": [{"view_model": "m", "providers": ["../x"]}]}"#,
            r#"{"format": 1, "extend": [{"view_model": "m"}]}"#,
        ] {
            assert!(parse_extensions("e", bad).is_err(), "{bad}");
        }
        assert!(parse_strings("s", r#"{"TXT_AVA_A": "a", "TXT_B": "b"}"#).is_err());
        assert!(parse_strings("s", r#"{"TXT_AVA_A": 1}"#).is_err());
        assert_eq!(stem("ava/fe/popups/ava_exit.pop", ".pop").unwrap(), "ava_exit");
        assert!(stem("ava/fe/popups/Ava Exit.pop", ".pop").is_err());
        let files = files::PortFiles;
        for (path, _) in all_files() {
            let text = read_text(&files, &format!("{ROOT}{path}")).unwrap();
            if let Some(view) = path.strip_prefix("views/") {
                Layout::parse(view, &text).unwrap();
            }
        }
        parse_strings("s", &read_text(&files, &format!("{ROOT}strings/eng_us.json")).unwrap()).unwrap();
        parse_extensions("e", &read_text(&files, &format!("{ROOT}viewmodels/extensions.json")).unwrap()).unwrap();
        overlay::Overlay::parse(&read_text(&files, &format!("{ROOT}nav/overlay.json")).unwrap()).unwrap();
        #[cfg(feature = "net")]
        {
            let net = read_text(&files, &format!("{ROOT}viewmodels/extensions_net.json")).unwrap();
            assert_eq!(parse_extensions("e", &net).unwrap(), [("pausemenu".into(), vec!["avapausemenu".into()])]);
            let base = read_text(&files, &format!("{ROOT}viewmodels/extensions.json")).unwrap();
            let pause = ("pausemenu".into(), vec!["avamodspause".into(), "avaphotopause".into()]);
            assert!(parse_extensions("e", &base).unwrap().contains(&pause));
            overlay::Overlay::parse(&read_text(&files, &format!("{ROOT}nav/overlay_net.json")).unwrap()).unwrap();
        }
    }

    #[test]
    fn the_port_strings_join_the_table_once_in_either_mode() {
        let strings = builtin_strings().unwrap();
        let mut loc = crate::game::loc::Localization::empty(crate::game::loc::Language::English);
        for key in ["TXT_AVA_BEST_NOT_KEPT_TITLE", "TXT_AVA_BEST_NOT_KEPT_FULL", "TXT_AVA_BEST_NOT_KEPT_NO_ID"] {
            assert!(strings.iter().any(|(k, t)| k == key && !t.is_empty()), "{key}");
        }
        for _ in 0..2 {
            for (k, t) in &strings {
                loc.add_port_string(k, t).unwrap();
            }
        }
        assert_eq!(loc.text("TXT_AVA_BEST_NOT_KEPT_TITLE"), "Best Not Saved");
        loc.strings.by_hash.insert(ssx_formats::t3db::loc_hash("TXT_AVA_X"), ("TXT_AVA_X".into(), None));
        assert!(loc.add_port_string("TXT_AVA_X", "x").is_err());
    }

    #[test]
    fn a_language_s_own_words_come_before_the_english_ones() {
        use crate::game::loc::{Language, Localization};
        let english: std::collections::BTreeMap<String, String> = builtin_strings().unwrap().into_iter().collect();
        let translated = |k: &str| k.starts_with("TXT_AVA_RNCHAT_") || k.starts_with("TXT_AVA_QUICK_");
        let words = ["Public", "Public", "Öffentlich", "Público", "Pubblico", "公開"];
        for (language, word) in Language::ALL.into_iter().zip(words) {
            let strings = builtin_strings_in(language).unwrap();
            assert_eq!(strings.len(), english.len(), "{language:?}: each key once");
            let mut loc = Localization::empty(language);
            for (k, t) in &strings {
                let e = english.get(k).unwrap_or_else(|| panic!("{language:?}: {k}"));
                assert_eq!(t.matches("%1s").count(), e.matches("%1s").count(), "{language:?}: {k}");
                let own = language == Language::English || t != e || t == "Hi!";
                assert!(!translated(k) || own, "{language:?}: {k} is not translated");
                loc.add_port_string(k, t).unwrap();
            }
            assert_eq!(loc.text("TXT_AVA_PUBLIC"), word);
            assert_eq!(loc.text("TXT_AVA_PUBLIC_EVENTS_OFF"), english["TXT_AVA_PUBLIC_EVENTS_OFF"]);
            assert_eq!(loc.text("TXT_AVA_OPT_WINDOW"), english["TXT_AVA_OPT_WINDOW"]);
        }
    }

    fn xbox_button(text: &str) -> Option<String> {
        let mut words: Vec<(&str, usize)> = Vec::new();
        let mut start = None;
        for (i, c) in text.char_indices().chain([(text.len(), ' ')]) {
            match (start, c.is_ascii_alphanumeric() || c == '\'') {
                (None, true) => start = Some(i),
                (Some(s), false) => {
                    words.push((&text[s..i], i));
                    start = None;
                }
                _ => {}
            }
        }
        let lower = text.to_ascii_lowercase();
        if lower.contains("stick click") || lower.contains("stick's click") {
            return Some("a stick's click".into());
        }
        for (n, &(w, end)) in words.iter().enumerate() {
            let before = n.checked_sub(1).map(|p| words[p].0);
            let face = ["A", "B", "X", "Y"].contains(&w);
            let named = ["LB", "RB", "LT", "RT", "LS", "RS", "BACK", "Guide"].contains(&w);
            let after = before.is_some_and(|b| ["pad's", "Pad", "Press", "press", "with"].contains(&b));
            if named || ((face || w == "Back") && after) || (face && text[end..].starts_with(':')) {
                return Some(w.into());
            }
        }
        None
    }

    #[test]
    fn the_ps3_wordings_name_no_xbox_button() {
        use crate::game::loc::PS3_SUFFIX;
        let strings: std::collections::BTreeMap<String, String> = builtin_strings().unwrap().into_iter().collect();
        let mut worded = Vec::new();
        for (key, text) in &strings {
            let Some(base) = key.strip_suffix(PS3_SUFFIX) else { continue };
            let b = strings.get(base).unwrap_or_else(|| panic!("{key}: no {base}"));
            assert!(xbox_button(b).is_some(), "{base}: {b:?} names no Xbox 360 button");
            assert_ne!(b, text, "{key}");
            worded.push(base);
        }
        const KEYBOARD: [&str; 2] = ["TXT_AVA_HUD_KEYS_CHOOSE", "TXT_AVA_HUD_KEYS_EDIT"];
        for (key, text) in &strings {
            if key.ends_with(PS3_SUFFIX) || KEYBOARD.contains(&key.as_str()) {
                continue;
            }
            let shown = strings.get(&format!("{key}{PS3_SUFFIX}")).unwrap_or(text);
            assert_eq!(xbox_button(shown), None, "{key}: {shown:?}");
        }
        assert!(KEYBOARD.iter().all(|k| xbox_button(&strings[*k]).is_some()), "the keyboard lines' exception is used");
        assert_eq!(worded.len(), 34, "{worded:?}");
        assert_eq!(xbox_button("Press Y on a server").as_deref(), Some("Y"));
        assert_eq!(xbox_button("LB/RB: part").as_deref(), Some("LB"));
        assert_eq!(xbox_button("A: take").as_deref(), Some("A"));
        assert_eq!(xbox_button("A list, a BACKUP, Back to the menus"), None);
    }

    #[test]
    fn the_mods_notice_opens_and_closes_on_the_menu() {
        let files = files::PortFiles;
        let pop = read_text(&files, &format!("{ROOT}popups/ava_mods_notice.pop")).unwrap();
        let def = crate::game::fe::popup::parse("ava_mods_notice", &pop).unwrap();
        assert!(def.use_override, "the host's text is the body");
        assert_eq!(def.buttons, [("TXT_OK".to_string(), "ava_mods_notice_ok".to_string())]);
        let overlay = overlay::Overlay::parse(&read_text(&files, &format!("{ROOT}nav/overlay.json")).unwrap()).unwrap();
        let (_, hub) = overlay.0.states.iter().find(|(_, s)| s["name"] == "AvaHub").unwrap();
        let on = |event: &str| {
            let list = hub["transitions"].as_array().unwrap();
            let t = list.iter().find(|t| t["event"] == event).unwrap();
            (t["targets"].clone(), t["actions"].clone())
        };
        let none = serde_json::json!([]);
        assert_eq!(on("ava_mods_notice"), (none.clone(), serde_json::json!([["pushPopup", ["ava_mods_notice"]]])));
        assert_eq!(on("ava_mods_notice_ok"), (none.clone(), serde_json::json!([["popPopup", ["ava_mods_notice"]]])));
        let (parent, region) = overlay.0.states.iter().find(|(_, s)| s["name"] == "AvaModsNotice").unwrap();
        assert_eq!(parent, "root");
        let close = &region["transitions"][0];
        assert_eq!(close["event"], "ava_mods_notice_close");
        assert_eq!(
            (close["targets"].clone(), close["actions"].clone()),
            (none, serde_json::json!([["popPopup", ["ava_mods_notice"]]]))
        );
    }

    #[test]
    fn the_mods_lists_callouts_name_their_buttons() {
        let files = files::PortFiles;
        let view: serde_json::Value =
            serde_json::from_str(&read_text(&files, &format!("{ROOT}views/ava_modmenu.json")).unwrap()).unwrap();
        let logic = &view["logic"];
        let button_of = |label: &str| {
            let buttons = logic["callouts"]["buttons"].as_array().unwrap();
            let icon = buttons.iter().find(|b| b["label"] == label).unwrap()["icon"].as_str().unwrap().to_string();
            match icon.as_str() {
                "CALLOUT_FACE_BUTTON_TERTIARY" => "DIGITAL_FOUR",
                "CALLOUT_FACE_BUTTON_QUATERNARY" => "DIGITAL_THREE",
                other => panic!("{label}: the icon {other}"),
            }
        };
        let action_of = |key: &str| {
            let inputs = logic["inputs"].as_array().unwrap();
            inputs.iter().find(|i| i["key"] == key).unwrap()["action"].as_str().unwrap().to_string()
        };
        assert_eq!(action_of(button_of("TXT_AVA_MODS_ASSIGN_KEY")), "A_AvaModsKey");
        assert_eq!(action_of(button_of("TXT_AVA_MODS_CLEAR_KEY")), "A_AvaModsClearKey");
    }

    #[test]
    fn the_port_views_keep_the_discs_text_roles_and_frame() {
        use crate::author::{CellDef, ChildKind, MenuKind, TextFit};
        let files = files::PortFiles;
        for (path, _) in all_files() {
            let Some(view) = path.strip_prefix("views/") else { continue };
            let l = Layout::parse(view, &read_text(&files, &format!("{ROOT}{path}")).unwrap()).unwrap();
            let at = |path: &str| -> Option<(f32, f32)> {
                let mut sym = l.symbol(&l.view_symbol)?;
                let (mut x, mut y) = (l.view_x, l.view_y);
                let mut parts = path.split('.').peekable();
                while let Some(p) = parts.next() {
                    let c = sym.children.iter().find(|c| c.instance == p)?;
                    (x, y) = (x + c.x, y + c.y);
                    match (&c.kind, parts.peek()) {
                        (_, None) => return Some((x, y)),
                        (ChildKind::Symbol(r), Some(_)) => sym = l.symbol(r)?,
                        _ => return None,
                    }
                }
                None
            };
            let name = |target: &str| target.rsplit('.').next().is_some_and(|n| n.starts_with("txtName"));
            for s in &l.symbols {
                for c in &s.children {
                    if let ChildKind::Text(t) = &c.kind {
                        assert!(t.size >= 18.0, "{view} {}.{}: {} px", s.name, c.instance, t.size);
                    }
                }
                if let Some(CellDef::Own { shrink, .. }) = &s.cell {
                    assert!(shrink.iter().all(|t| name(t)), "{view} {}: {shrink:?}", s.name);
                }
            }
            for t in l.logic.texts.iter().filter(|t| t.fit == TextFit::Shrink) {
                assert!(name(&t.target), "{view} {}: shrinks", t.target);
            }
            let line = |t: &crate::author::TextDef| {
                let units = match t.font.as_str() {
                    "DIN Engschrift Std" => 959.0 + 256.0,
                    "DIN Mittelschrift Std" => 961.0 + 256.0,
                    other => panic!("no metrics for {other:?}"),
                };
                (units * t.size * 20.0 / 1024.0f32).round() as i32
            };
            let one_line = |t: &crate::author::TextDef, what: &str| {
                let free = (t.height * 20.0) as i32 - 80 - line(t);
                assert!((0..20).contains(&free), "{view} {what}: {free} twips free in its text rectangle");
            };
            for s in &l.symbols {
                let Some(CellDef::Own { shrink, .. }) = &s.cell else { continue };
                for name in shrink {
                    let c = s.children.iter().find(|c| c.instance == *name).unwrap();
                    let ChildKind::Text(t) = &c.kind else { panic!("{view} {}.{name}", s.name) };
                    one_line(t, &format!("{}.{name}", s.name));
                }
            }
            for target in l.logic.texts.iter().filter(|t| t.fit == TextFit::Shrink).map(|t| &t.target) {
                let mut sym = l.symbol(&l.view_symbol).unwrap();
                let mut parts = target.split('.').peekable();
                while let Some(p) = parts.next() {
                    let c = sym.children.iter().find(|c| c.instance == p).unwrap();
                    match (&c.kind, parts.peek()) {
                        (ChildKind::Text(t), None) => one_line(t, target),
                        (ChildKind::Symbol(r), Some(_)) => sym = l.symbol(r).unwrap(),
                        _ => panic!("{view} {target}"),
                    }
                }
            }
            let scale = l.logic.sd.as_ref().and_then(|sd| sd.scale);
            if at("mcDetailsPanel").is_some() {
                let edges = l.logic.panels.iter().filter_map(|p| at(&p.target).map(|(x, _)| (x, x + p.width)));
                let (left, right) = edges.fold((f32::MAX, f32::MIN), |(a, b), (x0, x1)| (a.min(x0), b.max(x1)));
                assert_eq!((left, right, scale), (90.0, 1170.0, Some(0.75)), "{view}");
                let k = 0.75;
                assert!(640.0 - (640.0 - left) * k >= 226.0 && 640.0 + (right - 640.0) * k <= 1048.0, "{view}");
            } else {
                assert_eq!(scale, None, "{view}");
            }
            if let Some(c) = &l.logic.callouts {
                assert!(!c.target.contains('.'), "{view}: {}", c.target);
            }
            if let Some(c) = &l.logic.callouts
                && !["ava_keyboard", "ava_quickchat", "ava_hudlayout"].contains(&l.view.as_str())
            {
                let place = match l.view.as_str() {
                    "ava_quitback" => (1080.0, 544.0),
                    "ava_feedevents" => (889.0, 602.0),
                    "ava_shareevent" => (96.0, 594.0),
                    _ => (90.0, 634.0),
                };
                assert_eq!(at(&c.target), Some(place), "{view}");
            }
            let table = at("mcTablePanel").is_some();
            for b in &l.logic.scrollbars {
                let menu = l.logic.menus.iter().find(|m| m.target == b.menu).unwrap();
                let (width, rows) = match &menu.kind {
                    MenuKind::List { cell_width, rows, .. } => (*cell_width, *rows),
                    MenuKind::Grid { .. } => continue,
                };
                let right = at(&menu.target).map(|(x, _)| x + width + if table { 5.0 } else { 2.0 });
                assert_eq!(at(&b.target).map(|(x, _)| x), right, "{view} {}", b.target);
                if !table {
                    continue;
                }
                assert_eq!(at("mcStripes"), at(&menu.target), "{view}");
                let top =
                    l.symbol(&l.view_symbol).unwrap().children.iter().find(|c| c.instance == "mcStripes").unwrap();
                let ChildKind::Symbol(stripes) = &top.kind else { panic!("{view}: mcStripes") };
                let stripes = &l.symbol(stripes).unwrap().children;
                assert_eq!(stripes.len(), rows.div_ceil(2) as usize, "{view}");
                for (k, c) in stripes.iter().enumerate() {
                    let ChildKind::Rect(r) = &c.kind else { panic!("{view} {}: not a rect", c.instance) };
                    assert_eq!((r.width, r.height, r.color), (width, 36.0, [0x43, 0x7e, 0x89, 17]), "{view}");
                    assert!((c.y - 2.0 - 68.0 * k as f32).abs() < 0.06, "{view} {}: y {}", c.instance, c.y);
                }
            }
            if table {
                let menu = l.logic.menus.iter().find(|m| m.target == "mcRows").unwrap();
                let (rows, band) = (at("mcRows").unwrap(), at("mcHeaderPanel").unwrap());
                let cell = l.symbol(&menu.cell).unwrap();
                for c in l.symbol(&l.view_symbol).unwrap().children.iter().filter(|c| c.instance.starts_with("txtCol"))
                {
                    let ChildKind::Text(h) = &c.kind else { panic!("{view} {}: not a text", c.instance) };
                    let name = format!("txt{}", &c.instance["txtCol".len()..]);
                    let r =
                        cell.children.iter().find(|r| r.instance == name).unwrap_or_else(|| panic!("{view} {name}"));
                    let ChildKind::Text(t) = &r.kind else { panic!("{view} {name}: not a text") };
                    let (x, y) = at(&c.instance).unwrap();
                    assert_eq!((x, h.width, h.align), (rows.0 + r.x, t.width, t.align), "{view} {}", c.instance);
                    assert_eq!(y, band.1 + 7.0, "{view} {}", c.instance);
                }
            }
        }
    }

    #[test]
    fn every_own_cells_text_sits_centred_in_its_highlight() {
        use crate::author::{CellDef, ChildKind};
        const BAR_Y: f32 = 1.0 + 25.0 - 30.0 * 0.833_328_25;
        let line = |font: &str| match font {
            "DIN Engschrift Std" => (959.0 + 256.0) / 1024.0,
            "DIN Mittelschrift Std" => (961.0 + 256.0) / 1024.0,
            other => panic!("no metrics for {other:?}"),
        };
        let files = files::PortFiles;
        let mut cells = 0;
        for (path, _) in all_files() {
            let Some(view) = path.strip_prefix("views/") else { continue };
            let l = Layout::parse(view, &read_text(&files, &format!("{ROOT}{path}")).unwrap()).unwrap();
            for s in &l.symbols {
                let Some(CellDef::Own { texts, highlight, height, .. }) = &s.cell else { continue };
                let hl = s.children.iter().find(|c| c.instance == *highlight).unwrap();
                let (top, bottom) = (hl.y + BAR_Y, hl.y + BAR_Y + height * 0.833_328_25);
                for (text, _) in texts {
                    let c = s.children.iter().find(|c| c.instance == *text).unwrap();
                    let ChildKind::Text(t) = &c.kind else { panic!("{view} {}.{text}: not a text", s.name) };
                    let (t0, t1) = (c.y + 2.0, c.y + 2.0 + line(&t.font) * t.size);
                    let off = (t0 + t1) / 2.0 - (top + bottom) / 2.0;
                    assert!(off.abs() <= 1.0, "{view} {}.{text}: {off:+.2} px off the band's centre", s.name);
                    assert!(top <= t0 && t1 <= bottom, "{view} {}.{text}: {t0}…{t1} out of {top}…{bottom}", s.name);
                }
                cells += 1;
            }
        }
        assert_eq!(cells, if cfg!(feature = "net") { 9 } else { 6 }, "own cells");
    }

    #[test]
    fn every_action_a_port_view_dispatches_is_declared() {
        let files = files::PortFiles;
        let mut store = crate::game::store::DataStore::default();
        for (path, _) in all_files() {
            if let Some(dd) = path.strip_prefix("viewmodels/datadefinitions/").and_then(|p| p.strip_suffix(".dd")) {
                store.add_definition(dd, &read_text(&files, &format!("{ROOT}{path}")).unwrap()).unwrap();
            }
        }
        let declared = |name: &str| store.definitions.values().any(|d| d.actions.iter().any(|(v, _)| v == name));
        let mut checked = 0;
        for (path, _) in all_files() {
            let Some(view) = path.strip_prefix("views/") else { continue };
            let layout = Layout::parse(view, &read_text(&files, &format!("{ROOT}{path}")).unwrap()).unwrap();
            let inputs = layout.logic.inputs.iter().filter_map(|i| match &i.what {
                crate::author::InputDo::Action { name, .. } => Some(name.as_str()),
                _ => None,
            });
            for name in inputs.chain(layout.logic.paging.iter().map(|p| p.setup.as_str())) {
                assert!(declared(name), "{view}: {name} is declared by no data definition");
                checked += 1;
            }
        }
        assert!(checked > 0);
    }

    #[test]
    fn every_data_a_port_view_binds_is_declared_by_its_providers() {
        let files = files::PortFiles;
        let mut store = crate::game::store::DataStore::default();
        for (path, _) in all_files() {
            let text = || read_text(&files, &format!("{ROOT}{path}")).unwrap();
            if let Some(dd) = path.strip_prefix("viewmodels/datadefinitions/").and_then(|p| p.strip_suffix(".dd")) {
                store.add_definition(dd, &text()).unwrap();
            } else if let Some(vm) = path.strip_prefix("viewmodels/").and_then(|p| p.strip_suffix(".vm")) {
                store.add_view_model(vm, &text()).unwrap();
            }
        }
        let mut checked = 0;
        for (path, _) in all_files() {
            let Some(view) = path.strip_prefix("views/") else { continue };
            let layout = Layout::parse(view, &read_text(&files, &format!("{ROOT}{path}")).unwrap()).unwrap();
            let providers: Vec<&String> =
                store.view_models.values().filter(|m| m.view == layout.view).flat_map(|m| &m.providers).collect();
            for name in &layout.logic.data {
                let declared = providers
                    .iter()
                    .filter_map(|p| store.definitions.get(p.as_str()))
                    .any(|d| d.data.iter().any(|(v, _, _)| v == name));
                assert!(declared, "{view}: {name} is declared by none of the providers {providers:?}");
                checked += 1;
            }
        }
        assert!(checked > 0);
    }

    #[test]
    fn no_two_port_views_share_a_symbols_name() {
        let files = files::PortFiles;
        let mut owners = std::collections::HashMap::new();
        for (path, _) in all_files() {
            let Some(view) = path.strip_prefix("views/") else { continue };
            let l = Layout::parse(view, &read_text(&files, &format!("{ROOT}{path}")).unwrap()).unwrap();
            for s in &l.symbols {
                if let Some(other) = owners.insert(s.name.clone(), view) {
                    panic!("{} is a symbol of {other} and of {view}", s.name);
                }
            }
        }
        assert!(owners.len() > 10);
    }

    #[test]
    fn the_flow_files_mod_check_knows_are_the_ports() {
        let flow = |p: &str| ["views/", "viewmodels/", "popups/", "nav/"].iter().any(|d| p.starts_with(d));
        let mut ours: Vec<(&str, &str, bool)> = FILES
            .iter()
            .map(|&(p, t)| (p, t, false))
            .chain(NET_FILES.iter().map(|&(p, t)| (p, t, true)))
            .filter(|(p, ..)| flow(p))
            .collect();
        ours.sort();
        let mut theirs = ssx_content::ui::flow::port::FILES.to_vec();
        theirs.retain(|&(_, _, net)| !net || cfg!(feature = "net"));
        theirs.sort();
        assert_eq!(ours.len(), theirs.len());
        assert!(ours == theirs, "the lists differ");
    }
}

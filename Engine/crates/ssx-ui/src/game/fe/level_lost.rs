use super::screens::id;
use super::{FeEnv, FrontEnd};

pub const MESSAGE: &str = "ava_level_lost";
pub const MESSAGE_OK: &str = "do_ava_level_lost_ok";
pub const MAX_REASON: usize = 250;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LevelLost {
    pub returning: bool,
    pub message_up: bool,
    pub disconnect_due: bool,
}

// PORT(choice): a level whose load fails is left as a quit leaves it (`doContinue`, or `A_GameQuit` while the new game
// waits for the drop) and the front end comes back; the loader's reason is shown in a one-button message over the
// loading screen (title, the reason, OK) when the port's layer is on, a map's ride telling it on the Maps page instead
// and a network session's level at the session's end (the host leaves the server, [`session_reason`]).
// The console has no such way back: its file system's error handler 0x823661A8 (set by 0x823643D8 through 0x8314C960
// as the `rwfilesys` manager's +0x13C, called by the device read 0x82FB2850 with `GetLastError` 0x82351A78) shows the
// system's dirty-disc message (0x8287CFC0 → `XamShowDirtyDiscErrorUI`, xam 0x2D9) and leaves the title for the
// dashboard (0x8287CFE0 → `XamLoaderLaunchTitle`, xam 0x1A4); its error screen has no live sender.
pub fn lost(fe: &mut FrontEnd, env: &mut FeEnv, reason: &str) {
    fe.busy.release(env, super::busy::LEVEL);
    fe.level_lost.returning = true;
    let map_ride = fe.ava.maps.riding.is_some();
    if fe.ava.hub.on && !map_ride && !fe.network_session && fe.popups.defs.iter().any(|d| d.name == MESSAGE) {
        let glyphs = fe.ava.glyphs.clone();
        let reason = super::ava::bounded(reason, MAX_REASON, glyphs.as_ref());
        let body = format!("{}\n\n{reason}", env.loc.text("TXT_AVA_LEVEL_LOST"));
        env.values.set_str(super::popup::POPUP_BODY, body);
        env.nav_events.push(MESSAGE.into());
        fe.level_lost.message_up = true;
        fe.note("the level did not come up: its message (ava_level_lost)");
    }
    if fe.profile.new_game_active() && fe.profile.new_game_state != 0 {
        super::flow::game_quit(fe, env);
    } else {
        super::flow::do_continue(fe, env);
        super::flow::leave_level(fe, env);
    }
}

pub fn session_reason(reason: &str) -> String {
    format!("the server's level did not load, the server is left: {}", super::ava::cut(reason, MAX_REASON))
}

pub fn message_ok(fe: &mut FrontEnd, env: &mut FeEnv) {
    fe.level_lost.message_up = false;
    fe.note("the level's message closed: the way back goes on");
    if std::mem::take(&mut fe.level_lost.disconnect_due) {
        super::flow::quitstage_disconnect(fe, env);
    }
}

// PORT(choice): while a lost level's message is up, `A_GameQuitComplete`'s disconnect popup (game mode 3 with the
// online service down: 0x825F2EE8…0x825F30A4, `flow::quitstage_disconnect`) waits for the message's OK, as the quit's
// return and the new game's flow do: both popups show the body UI 0x99 (`FE_PopupBody`), and the disconnect popup's
// push clears the stack (`pushPopup(globalevent_quitstage_disconnect_popup, pop_all)`), so raised at once it put its
// text in place of the message's reason and dropped the message with its OK, and the way back waited for good. The
// console has no lost level: its file error leaves the title (`lost`).
pub fn hold_disconnect(fe: &mut FrontEnd) -> bool {
    if !fe.level_lost.message_up {
        return false;
    }
    fe.level_lost.disconnect_due = true;
    fe.note("A_GameQuitComplete: the disconnect popup after the lost level's message");
    true
}

// PORT(choice): the port's nav overlay gives a lost level's `EquipmentLoading` (`nav/overlay.json`) the transitions
// that a Global Event's ordinary quit takes from `Gameplay` and its `QuitStaging` (`ssxgame.nav`), so the lost level
// ends where that quit ends: `go_to_globaldrop` to `GlobalDrop` (`Gameplay`'s; online the quit's return is the drop
// screen, [`return_screen`]); with the online service down `A_GameQuitComplete`'s popup and its close (`QuitStaging`'s
// `globalevent_quitstage_disconnect`: `pushPopup(globalevent_quitstage_disconnect_popup, pop_all)`;
// `globalevent_quitstage_disconnect_close_popup`: `popPopup`, `setQuitToMainMenu(disconnect, do_quit_action)`), whose
// return is the main menu (the FE manager's +0x2C, 0x82635B14), opened with the port's layer as its Project
// Avalanche menu (`go_to_ava_hub` to `AvaHub`, the overlay's own state; without the layer the disc's `go_to_menu`,
// which `EquipmentLoading` answers). The disc's `EquipmentLoading` answers none of those events: the console never
// leaves it but into its level.
pub fn return_screen(game_mode: i64) -> u32 {
    const GAMEPLAY_PREVIOUS: [u32; 6] =
        [id::MAIN_MENU, id::EQUIPMENT, id::EXPLORE_DROP, id::GLOBAL_DROP, id::QUICKTRACK, id::CAMPAIGN_DROP];
    GAMEPLAY_PREVIOUS[super::flow::previous_index(id::QUIT_STAGE, game_mode)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lost_level_returns_to_the_modes_drop_screen() {
        let event = |mode| super::super::screens::nav_event(return_screen(mode));
        assert_eq!(event(0), Some("go_to_exploredrop"));
        assert_eq!(event(2), Some("go_to_exploredrop"));
        assert_eq!(event(-1), Some("go_to_exploredrop"));
        assert_eq!(event(1), Some("go_to_campaigndrop"));
        assert_eq!(event(3), Some("go_to_globaldrop"));
    }

    #[test]
    fn a_sessions_lost_level_ends_it_with_the_reason_cut() {
        let short = "alps0103: no track folder (the disc's data0 or a mounted package)";
        assert_eq!(
            session_reason(short),
            "the server's level did not load, the server is left: alps0103: no track folder (the disc's data0 or a \
             mounted package)"
        );
        let long = "é".repeat(MAX_REASON + 40);
        let end = session_reason(&long);
        let reason = end.strip_prefix("the server's level did not load, the server is left: ").expect("the prefix");
        assert_eq!(reason.chars().count(), MAX_REASON);
        assert!(reason.ends_with("é..."));
        assert_eq!(session_reason(&"x".repeat(MAX_REASON)).chars().filter(|&c| c == 'x').count(), MAX_REASON);
    }
}

use super::*;
use crate::game::signin::reconnect;

impl FrontEnd {
    pub fn activate(&mut self, env: &mut FeEnv, provider: &str, view_model: &str) {
        match provider {
            "bootflow" => boot::activate(self, env),
            "menuhub" => menu::activate(self, env),
            "globe" => globe::activate(self, env, view_model),
            "gamemodes" => globe::activate_modes(self, env, view_model),
            "equipment" => equipment::activate(self, env),
            "equipmentloading" => loading::activate(self, env, view_model),
            "userdata" => self.publish.push("dp_user_data".into()),
            "activityfeed" => user::activate_feed(self, env),
            "pausemenu" => pause::activate(self, env),
            "postracemenu" => postrace::activate(self, env),
            "settings" => settings::activate(self, env),
            "unlocks" => unlocks::activate(self, env),
            raceresults::PROVIDER => raceresults::activate(self),
            "tutorialpausemenu" => tutorial_pause::activate(self),
            "tutorial" => self.tutorial_ui = true,
            "badges" => badges::activate(self),
            "activityfeedfriend" => ridernet::friends::activate(self, env, view_model),
            "credits" => self.publish.push(credits::DP.into()),
            "avakeyboard" => ava::keyboard::activate(self),
            "avahub" => ava::hub::activate(self, env),
            "avacredits" => self.publish.push(ava::credits::DP.into()),
            "avaoptions" => ava::options::activate(self, view_model),
            ava::launcher::PROVIDER => ava::launcher::activate(self),
            "avamaps" => ava::maps::activate(self, env),
            "avaevents" => ava::events::activate(self, env),
            ridernet::event_join::PROVIDER => ridernet::event_join::activate(self),
            ridernet::event_share::PROVIDER => {
                self.event_share.up = true;
                self.publish.push(ridernet::event_share::DP.into());
            }
            "avamodmenu" => ava::mods::activate(self),
            #[cfg(feature = "net")]
            "avaserverbrowser" => ava::browser::activate(self, env),
            #[cfg(feature = "net")]
            "avabrowserfilters" => ava::browser::filters::activate(self),
            #[cfg(feature = "net")]
            "avaplayers" => ava::session::players::activate(self),
            #[cfg(feature = "net")]
            "avachat" => ava::session::chat::activate(self),
            #[cfg(feature = "net")]
            "avaquickchat" => ava::session::chat::quick_activate(self),
            "music" => music::activate(self, env),
            "quicktrack" => quicktrack::activate(self, env),
            "awards" => awards::activate(self),
            "wallmenu" => wallmenu::activate(self, env),
            _ => {}
        }
    }

    pub fn deactivate(&mut self, env: &mut FeEnv, provider: &str, _view_model: &str) {
        match provider {
            "pausemenu" => pause::deactivate(self, env),
            "equipment" => equipment::deactivate(self),
            "equipmentloading" => loading::destroy(env),
            "postracemenu" => postrace::deactivate(self),
            "settings" => settings::deactivate(self),
            "tutorialpausemenu" => tutorial_pause::deactivate(self),
            "tutorial" => self.tutorial_ui = false,
            "badges" => badges::deactivate(self),
            "activityfeedfriend" => ridernet::friends::deactivate(self, env),
            "wallmenu" => wallmenu::deactivate(self, env),
            "music" => music::deactivate(self, env),
            "onlinepass" => onlinepass::destroy(self),
            "gameactions" => crate::game::economy::moneypack::destroy(self),
            "globe" => globe::destroy(self, env),
            "customevent" => globe::custom_event::destroy(self),
            "quicktrack" => quicktrack::deactivate(self),
            "awards" => awards::deactivate(self),
            "notification" => self.notifications.live = false,
            "unlocks" => self.unlocks_hint_wait = false,
            raceresults::PROVIDER => {
                ridernet::friend_card::abandon_results(self, env);
                raceresults::destroy(self);
            }
            "avakeyboard" => ava::keyboard::deactivate(self),
            "avahub" => ava::hub::deactivate(self),
            ava::launcher::PROVIDER => ava::launcher::deactivate(self),
            "avamaps" => ava::maps::deactivate(self),
            "avaevents" => ava::events::deactivate(self, env),
            ridernet::event_join::PROVIDER => ridernet::event_join::deactivate(self),
            ridernet::event_share::PROVIDER => self.event_share.up = false,
            "avamodmenu" => ava::mods::deactivate(self, env),
            ava::hud_layout::PROVIDER => ava::hud_layout::deactivate(self),
            #[cfg(feature = "net")]
            "avaserverbrowser" => ava::browser::deactivate(self),
            #[cfg(feature = "net")]
            "avaplayers" => ava::session::players::deactivate(self),
            #[cfg(feature = "net")]
            "avachat" => ava::session::chat::deactivate(self),
            #[cfg(feature = "net")]
            "avaquickchat" => ava::session::chat::quick_deactivate(self),
            _ => {}
        }
    }

    pub fn action(&mut self, env: &mut FeEnv, provider: &str, action: &str, param: &ActionParam) {
        self.note(format!("action {action} ({provider}, {})", param.number));
        match provider {
            "bootflow" => boot::action(self, env, action, param.number),
            "menuhub" if action == menu::SPONSORED_EVENT => menu::select_sponsored(self, env, param.number),
            "menuhub" => menu::action(self, env, action),
            "equipment" => equipment::action(self, env, action, param),
            "activityfeed" => user::feed_action(self, env, action),
            "pausemenu" => pause::action(self, env, action),
            "hud" => hud_provider::action(self, env, action, param),
            "postracemenu" => postrace::action(self, env, action),
            "settings" => settings::action(self, env, action, param),
            "unlocks" => unlocks::action(self, env, action),
            "notification" => notify::action(self, env, action, param),
            "tutorial" => hint::tutorial_action(self, env, action, param),
            "tutorialpausemenu" => tutorial_pause::action(self, env, action, param),
            "badges" => badges::action(self, action, param),
            "activityfeedfriend" => ridernet::friends::action(self, env, action, param),
            "wallmenu" => wallmenu::action(self, env, action),
            "music" => music::action(self, env, action, param),
            "quicktrack" => quicktrack::action(self, env, action, param.number),
            "awards" => awards::action(self, env, action),
            "errorscreen" => errorscreen::action(self, env, action),
            "onlinepass" => onlinepass::action(self, action),
            "globe" => globe::custom_list::action(self, env, action, param),
            "customevent" => globe::custom_event::action(self, env, action, param),
            "avakeyboard" => ava::keyboard::action(self, env, action, param),
            "avahub" => ava::hub::action(self, env, action, param.number),
            "avamainmenu" => ava::hub::main_menu_action(self, env, action),
            "avaoptions" => ava::options::action(self, env, action, param),
            ava::launcher::PROVIDER => ava::launcher::action(self, env, action, param),
            "avamaps" => ava::maps::action(self, env, action, param),
            "avaevents" => ava::events::action(self, env, action, param),
            ridernet::event_join::PROVIDER => ridernet::event_join::action(self, env, action),
            ridernet::event_share::PROVIDER => ridernet::event_share::action(self, env, action),
            "avamodmenu" => ava::mods::action(self, env, action, param),
            ava::hud_layout::PROVIDER => ava::hud_layout::action(self, env, action, param),
            "avamodspause" => pause::mods(self, env, action),
            "avaphotopause" => ava::photo::action(self, env, action),
            #[cfg(feature = "net")]
            "avaserverbrowser" => ava::browser::action(self, env, action, param),
            #[cfg(feature = "net")]
            "avapausemenu" => ava::session::pause::action(self, env, action),
            #[cfg(feature = "net")]
            "avaplayers" => ava::session::players::action(self, env, action, param),
            #[cfg(feature = "net")]
            "avaquickchat" => ava::session::chat::quick_action(self, env, action, param),
            "gameactions" if action == "A_AudioPlaySFX" => self.play_sound(param.number as i32),
            "gameactions" if action == "A_GameQuit" => flow::game_quit(self, env),
            "gameactions" if action == "A_GameRestart" => pause::game_restart(self, env),
            "gameactions" if action == "A_LiveEventOnlineDisconnected" => {
                crate::game::liveevents::disconnect::online_disconnected(self, env);
            }
            "gameactions" if action == "A_EconomyRequestMoney" => crate::game::economy::moneypack::request(self, env),
            "gameactions" if action == "A_GameQuitComplete" => flow::game_quit_complete(self, env),
            "gameactions" if action == "A_GameHeadToHeadReadyUpToggle" => {
                self.live_calls.push(crate::game::liveevents::front::Call::ReadyUpToggle);
            }
            "gameactions" if action == "A_GameGameplayStarted" => self.go_to_screen(env, screens::id::HUD),
            "gameactions" if action == "ControllerPull" => {
                self.note("nav event globalpopup_open_controllerpull (no transition of ssxgame.nav takes it)");
                env.nav_events.push("globalpopup_open_controllerpull".into());
            }
            "raceresults" if action == "A_TrackUpvote" => recommend::track_upvote(self, env),
            #[cfg(feature = "net")]
            "raceresults" if action == "A_GameAdvanceScreen" && self.ava.session.rounds.is_some() => {
                ava::session::players::open_over_results(self, env);
            }
            "raceresults" if action == "A_GameAdvanceScreen" => {
                let success = self.last_success.unwrap_or(false);
                flow::results_advance(self, env, success)
            }
            "raceresults" if matches!(action, "A_GameRestartStage" | "A_GameQuitStage" | "A_GameAdvanceFlow") => {
                crate::game::liveevents::results_screen::action(self, env, action)
            }
            "gamemodes" if action == "A_TrackProgressionAnimComplete" => {
                env.values.set_bool(progression::ANIM_COMPLETE, true);
            }
            _ => {}
        }
    }

    pub fn data_action(&mut self, env: &mut FeEnv, provider: &str, dp: &str, action: &str, param: &ActionParam) {
        self.note(format!("data action {action} on {dp} ({provider})"));
        match (provider, action) {
            ("settings", _) => settings::data_action(self, env, dp, action, param),
            ("music", _) => music::data_action(self, env, dp, action, param),
            ("avaoptions", _) => ava::options::data_action(self, env, dp, action, param),
            #[cfg(feature = "net")]
            ("avabrowserfilters", _) => ava::browser::filters::data_action(self, env, dp, action, param),
            ("wallmenu", _) => wallmenu::data_action(self, env, action),
            ("customevent", _) => globe::custom_event::data_action(self, env, dp, action, param),
            (raceresults::PROVIDER, "A_RaceResultsGetCallout") => raceresults::get_callout(self, env, param),
            (raceresults::PROVIDER, "A_OnlineViewProfile") => raceresults::view_profile(self, env, param),
            ("globe", "A_GameAdvanceScreen") => globe::advance(self, env),
            ("globe", "A_GamePreviousScreen") => globe::previous(self, env),
            ("globe", "A_GameFreeride") => globe::freeride(self, env),
            ("globe", "A_OnlineViewProfile") => globe::view_profile(self, env),
            ("equipmentloading", "A_EquipmentLoadingBackgroundLoaded") => flow::loading_screen_loaded(self),
            ("equipmentloading", _) => {}
            _ => {}
        }
    }

    pub fn nav_action(&mut self, env: &mut FeEnv, name: &str, args: &[String]) -> bool {
        let arg = args.first().map(String::as_str).unwrap_or("");
        match name {
            "set_dimmer_state" | "push_dimmer_state" | "pop_dimmer_state" => self.dimmer.nav(name, arg),
            "show_selected_drop_info" | "hide_selected_drop_info" => {
                self.user.drop_info_shown = name == "show_selected_drop_info";
                self.publish.push("dp_drop_data".into());
            }
            "doContinue" | "doQuit" => flow::do_continue(self, env),
            "doRestart" => pause::do_restart(self, env),
            "do_skip_race" => flow::do_skip_race(self, env),
            raceresults::CONFIRM_ACTION => raceresults::confirm(self),
            raceresults::FORFEIT_ACTION => raceresults::forfeit(self),
            "do_event_quit" | "do_event_restart" | "do_restart_never_show_again" | "do_close_popup" => {
                pause::nav_action(self, env, name);
            }
            "do_event_equipment_quit_yes" => crate::game::hud::nis::equipment_quit_yes(self, env),
            "do_event_equipment_quit_no" => crate::game::hud::nis::equipment_quit_no(self, env),
            "do_exit_settings_without_save"
            | "do_reset_gameplay_settings"
            | "do_reset_audio_settings"
            | "do_reset_tutorial_messages" => {
                settings::nav_action(self, env, name);
            }
            "sell_confirm" | "advance_to_game" | "advance_to_game_confirmed" | "never_show_low_survive_again" => {
                equipment::nav_action(self, env, name);
            }
            "evaluatePrevious" => flow::evaluate_previous(self, env, args),
            "setQuitToMainMenu" => flow::set_quit_to_main_menu(self, env, args),
            "init_liveevents_mode" => globe::live::init_liveevents_mode(self, env),
            "init_explore_mode" => globe::live::init_explore_mode(self, env),
            "do_reset_music_selection" => music::do_reset(self),
            "populateQuickTracks" => quicktrack::populate_tracks(self),
            "populateQuickBoarders" => quicktrack::populate_boarders(self, env),
            "populateQuickBoards" => quicktrack::populate_boards(self, env),
            ava::hub::EXIT_ACTION => ava::hub::exit(self),
            n if n.starts_with("do_ava_friends_") => ridernet::friends::nav_action(self, env, n),
            ava::ridernet::SIGN_IN_ACTION
            | ava::ridernet::CANCEL_ACTION
            | ava::ridernet::CLOSED_ACTION
            | ava::ridernet::ACCOUNT_ACTION => {
                ava::ridernet::nav_action(self, env, name);
            }
            reconnect::DO_FE_SIGNIN | reconnect::DO_RECONNECT_SUCCESS | reconnect::DO_RECONNECT_CANCEL => {
                reconnect::nav_action(self, env, name);
            }
            ridernet::friends::NETWORK_DISCONNECT_ACTION if self.friend_screen.active => {
                ridernet::friends::network_disconnect(self, env);
            }
            ava::maps::MESSAGE_OK => ava::maps::nav_action(self),
            ava::launcher::CONFIRM_YES | ava::launcher::CONFIRM_NO => ava::launcher::nav_action(self, name),
            "do_ava_join_yes" | "do_ava_join_no" | "do_ava_join_ok" => {
                ridernet::event_entry::front::nav_action(self, env, name);
            }
            level_lost::MESSAGE_OK => level_lost::message_ok(self, env),
            ava::mods::CONFIRM_YES | ava::mods::CONFIRM_NO | ava::mods::MESSAGE_OK => {
                ava::mods::nav_action(self, name);
            }
            "do_ava_options_discard" | "do_ava_options_reset" | "do_ava_settings_replace" | "do_ava_settings_keep" => {
                ava::options::nav_action(self, env, name);
            }
            #[cfg(feature = "net")]
            "do_ava_connect_cancel" | "do_ava_browser_message_ok" | "do_ava_link_yes" | "do_ava_link_no" => {
                ava::browser::connect::nav_action(self, env, name);
            }
            #[cfg(feature = "net")]
            "do_ava_browser_filters_discard" | "do_ava_browser_filters_reset" => {
                ava::browser::filters::nav_action(self, env, name);
            }
            "enterFE" | "enterGameplay" | "activityfeedwelcomestart" | "setGlobeInputEnabled" | "enter_online_mode" => {
                flow::misc_nav(self, env, name, arg)
            }
            "saveload_popup_open" | "saveload_popup_close" => {
                if env.values.bool(savemgr::POPUP_DISABLE_INPUT) {
                    self.input_lock += if name == "saveload_popup_open" { -1 } else { 1 };
                }
            }
            _ => return false,
        }
        true
    }
}

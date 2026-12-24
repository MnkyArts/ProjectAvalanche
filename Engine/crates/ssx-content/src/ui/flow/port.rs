pub type PortFile = (&'static str, &'static str, bool);

macro_rules! port_flow {
    ($($net:literal $path:literal),* $(,)?) => {
        &[$(($path, include_str!(concat!("../../../../../assets/fe/", $path)), $net)),*]
    };
}

pub const FILES: &[PortFile] = port_flow![
    false "views/ava_keyboard.json",
    false "views/ava_hub.json",
    false "views/ava_maps.json",
    false "views/ava_options.json",
    false "views/ava_launcher.json",
    false "views/ava_modmenu.json",
    false "viewmodels/avamodmenu.vm",
    false "viewmodels/avamodmenupause.vm",
    false "views/ava_hudlayout.json",
    false "viewmodels/avahudlayout.vm",
    false "viewmodels/avahudlayoutpause.vm",
    false "viewmodels/datadefinitions/avahudlayout.dd",
    false "viewmodels/avakeyboard.vm",
    false "viewmodels/avahub.vm",
    false "viewmodels/avamaps.vm",
    false "viewmodels/avacredits.vm",
    false "viewmodels/avaoptions.vm",
    false "viewmodels/avalauncher.vm",
    false "viewmodels/avaoptionspage.vm",
    false "viewmodels/avaoptionsgame.vm",
    false "viewmodels/avaoptionscalibration.vm",
    false "viewmodels/extensions.json",
    false "viewmodels/datadefinitions/avamodmenu.dd",
    false "viewmodels/datadefinitions/avamodspause.dd",
    false "viewmodels/datadefinitions/avaphotopause.dd",
    false "viewmodels/datadefinitions/avascreenback.dd",
    false "viewmodels/datadefinitions/avakeyboard.dd",
    false "viewmodels/datadefinitions/avahub.dd",
    false "viewmodels/datadefinitions/avamaps.dd",
    false "viewmodels/datadefinitions/avamainmenu.dd",
    false "viewmodels/datadefinitions/avacredits.dd",
    false "viewmodels/datadefinitions/avaoptions.dd",
    false "viewmodels/datadefinitions/avalauncher.dd",
    false "popups/ava_mods_confirm.pop",
    false "popups/ava_mods_message.pop",
    false "popups/ava_mods_notice.pop",
    false "popups/ava_exit.pop",
    false "popups/ava_options_reset.pop",
    false "popups/ava_launcher_confirm.pop",
    false "popups/ava_net_message.pop",
    false "popups/ava_maps_message.pop",
    false "popups/ava_level_lost.pop",
    false "popups/ava_settings_broken.pop",
    false "popups/ava_settings_newer.pop",
    false "popups/ava_hud_settings_broken.pop",
    false "popups/ava_hud_settings_newer.pop",
    false "nav/overlay.json",
    true "viewmodels/avaserverbrowser.vm",
    true "viewmodels/avabrowserfilters.vm",
    true "viewmodels/avaplayers.vm",
    true "viewmodels/avachat.vm",
    true "viewmodels/avaquickchat.vm",
    true "viewmodels/extensions_net.json",
    true "viewmodels/datadefinitions/avaserverbrowser.dd",
    true "viewmodels/datadefinitions/avabrowserfilters.dd",
    true "viewmodels/datadefinitions/avaplayers.dd",
    true "viewmodels/datadefinitions/avachat.dd",
    true "viewmodels/datadefinitions/avaquickchat.dd",
    true "viewmodels/datadefinitions/avapausemenu.dd",
    true "popups/ava_connecting.pop",
    true "popups/ava_downloading.pop",
    true "popups/ava_browser_message.pop",
    true "popups/ava_link_confirm.pop",
    true "popups/ava_options_message.pop",
    true "popups/ava_name_refused.pop",
    true "popups/ava_name_settings_broken.pop",
    true "popups/ava_name_settings_newer.pop",
    true "popups/ava_leave_server.pop",
    true "nav/overlay_net.json",
    true "views/ava_browser.json",
    true "views/ava_players.json",
    true "views/ava_chat.json",
    true "views/ava_quickchat.json",
];

pub fn has(id: &crate::id::ContentId) -> bool {
    id.namespace() == crate::id::PORT_NAMESPACE
        && id.kind() == crate::id::Kind::Ui
        && FILES.iter().any(|(path, _, _)| {
            path.rsplit_once('.').is_some_and(|(stem, ext)| matches!(ext, "vm" | "dd" | "pop") && stem == id.path())
        })
}

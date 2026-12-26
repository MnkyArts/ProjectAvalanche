pub mod backdrop;
pub mod browse;
pub mod content;
pub mod corners;
pub mod css;
pub mod dialog;
pub mod drawer;
pub mod footer;
pub mod frame;
pub mod hosting;
mod line_break;
pub mod log_rows;
pub mod nav;
pub mod panel;
pub mod parts;
pub mod picture;
pub mod play_page;
pub mod play_state;
pub mod settings;
pub mod shapes;
pub mod shell;
pub mod style;
#[cfg(test)]
pub mod test_pass;
pub mod text;
pub mod theme;
pub mod titlebar;
pub mod vector;
pub mod widgets;

pub(crate) const DISCORD: &str = "https://discord.com/invite/XrFGQEfwdJ";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Play,
    Content,
    Hosting,
    Settings,
}

impl Page {
    pub const ALL: [Self; 4] = [Self::Play, Self::Content, Self::Hosting, Self::Settings];

    pub fn turned(from: Self, step: isize) -> Self {
        let at = Self::ALL.iter().position(|p| *p == from).unwrap_or(0) as isize;
        Self::ALL[(at + step).rem_euclid(Self::ALL.len() as isize) as usize]
    }

    pub const NAMES: [&str; 4] = ["play", "content", "hosting", "settings"];

    pub fn parse(name: &str) -> Option<Self> {
        let name = name.to_ascii_lowercase();
        Self::NAMES.iter().position(|n| *n == name).map(|i| Self::ALL[i])
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuItem {
    Page(Page),
    Exit,
}

impl MenuItem {
    pub const ALL: [Self; 5] = [
        Self::Page(Page::Play),
        Self::Page(Page::Content),
        Self::Page(Page::Hosting),
        Self::Page(Page::Settings),
        Self::Exit,
    ];

    pub fn moved(self, step: isize) -> Self {
        let at = Self::ALL.iter().position(|m| *m == self).unwrap_or(0) as isize;
        Self::ALL[(at + step).clamp(0, Self::ALL.len() as isize - 1) as usize]
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Page(Page::Play) => "menu_play",
            Self::Page(Page::Content) => "menu_content",
            Self::Page(Page::Hosting) => "menu_hosting",
            Self::Page(Page::Settings) => "menu_settings",
            Self::Exit => "menu_exit",
        }
    }
}

pub trait Section: Copy + PartialEq + Default + 'static {
    const ALL: &'static [(Self, &'static str)];
    const NAMES: &'static [&'static str];

    fn parse(name: &str) -> Option<Self> {
        let name = name.to_ascii_lowercase();
        Self::NAMES.iter().position(|n| *n == name).map(|i| Self::ALL[i].0)
    }

    fn label(self) -> &'static str {
        Self::ALL.iter().find(|(s, _)| *s == self).map_or("", |(_, l)| l)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ContentTab {
    #[default]
    Installed,
    Browse,
    Dlc,
}

impl Section for ContentTab {
    const ALL: &'static [(Self, &'static str)] =
        &[(Self::Installed, "Installed"), (Self::Browse, "Browse mods"), (Self::Dlc, "DLC & updates")];
    const NAMES: &'static [&'static str] = &["installed", "browse", "dlc"];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ModsView {
    #[default]
    Installed,
    Mount,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SettingsTab {
    Display,
    #[default]
    Graphics,
    Audio,
    Controls,
    Gameplay,
    Profiles,
    Account,
    Privacy,
    Updates,
    Launcher,
    GameData,
    Storage,
    Troubleshooting,
    DeveloperTools,
    About,
}

impl SettingsTab {
    pub const GROUPS: [(&'static str, &'static [SettingsTab]); 5] = [
        ("GAME", &[Self::Display, Self::Graphics, Self::Audio, Self::Controls, Self::Gameplay]),
        ("PLAYER", &[Self::Profiles, Self::Account, Self::Privacy]),
        ("LAUNCHER", &[Self::Updates, Self::Launcher]),
        ("DATA", &[Self::GameData, Self::Storage]),
        ("HELP", &[Self::Troubleshooting, Self::DeveloperTools, Self::About]),
    ];

    pub fn name(self) -> &'static str {
        self.label()
    }

    pub fn group(self) -> &'static str {
        Self::GROUPS.iter().find(|(_, s)| s.contains(&self)).map_or("", |(g, _)| g)
    }

    pub fn resets(self) -> bool {
        matches!(self, Self::Display | Self::Graphics | Self::Audio | Self::Gameplay)
    }
}

impl Section for SettingsTab {
    const ALL: &'static [(Self, &'static str)] = &[
        (Self::Display, "Display"),
        (Self::Graphics, "Graphics"),
        (Self::Audio, "Audio"),
        (Self::Controls, "Controls"),
        (Self::Gameplay, "Gameplay"),
        (Self::Profiles, "Profiles"),
        (Self::Account, "Account"),
        (Self::Privacy, "Privacy & links"),
        (Self::Updates, "Updates"),
        (Self::Launcher, "Launcher"),
        (Self::GameData, "Game data"),
        (Self::Storage, "Storage & backups"),
        (Self::Troubleshooting, "Troubleshooting"),
        (Self::DeveloperTools, "Developer tools"),
        (Self::About, "About"),
    ];
    const NAMES: &'static [&'static str] = &[
        "display",
        "graphics",
        "audio",
        "controls",
        "gameplay",
        "profiles",
        "account",
        "privacy",
        "updates",
        "launcher",
        "data",
        "storage",
        "troubleshooting",
        "developer",
        "about",
    ];

    fn parse(name: &str) -> Option<Self> {
        let name = name.to_ascii_lowercase();
        if name == "game" {
            return Some(Self::Gameplay);
        }
        let by_name = Self::NAMES.iter().position(|n| *n == name).map(|i| Self::ALL[i].0);
        by_name.or_else(|| Self::ALL.iter().find(|(_, l)| l.to_ascii_lowercase() == name).map(|(s, _)| *s))
    }
}

pub fn tab_names(page: Page) -> &'static [&'static str] {
    match page {
        Page::Play | Page::Hosting => &[],
        Page::Content => ContentTab::NAMES,
        Page::Settings => SettingsTab::NAMES,
    }
}

pub fn tab_known(page: Page, name: &str) -> bool {
    match page {
        Page::Play | Page::Hosting => false,
        Page::Content => ContentTab::parse(name).is_some() || name.eq_ignore_ascii_case(TAB_MOUNT),
        Page::Settings => SettingsTab::parse(name).is_some(),
    }
}

pub const TAB_MOUNT: &str = "mount";

pub const TAB_BROWSE: &str = "browse";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_and_tab_names() {
        assert_eq!(Page::parse("play"), Some(Page::Play));
        assert_eq!(Page::parse("Settings"), Some(Page::Settings));
        assert_eq!(Page::parse("hosting"), Some(Page::Hosting));
        assert_eq!(Page::parse("content"), Some(Page::Content));
        for old in ["setup", "host", "mods", "online", "extras"] {
            assert_eq!(Page::parse(old), None, "{old}");
        }
        assert_eq!(ContentTab::parse("browse"), Some(ContentTab::Browse));
        assert_eq!(ContentTab::parse("dlc"), Some(ContentTab::Dlc));
        for old in ["mods", "update", "data"] {
            assert_eq!(ContentTab::parse(old), None, "{old}");
        }
        assert!(tab_known(Page::Content, "mount") && !tab_known(Page::Hosting, "host"));
        assert_eq!(SettingsTab::parse("controls"), Some(SettingsTab::Controls));
        assert_eq!(SettingsTab::parse("game"), Some(SettingsTab::Gameplay));
        assert_eq!(SettingsTab::parse("Privacy & links"), Some(SettingsTab::Privacy));
        assert_eq!(SettingsTab::parse("storage & backups"), Some(SettingsTab::Storage));
        assert_eq!(SettingsTab::Storage.group(), "DATA");
        assert_eq!(
            (SettingsTab::parse("account"), SettingsTab::Account.group()),
            (Some(SettingsTab::Account), "PLAYER")
        );
        for old in ["output", "movies", "menus", "multiplayer", "discord"] {
            assert_eq!(SettingsTab::parse(old), None, "{old}");
        }
        fn named<T: Section + std::fmt::Debug>() {
            assert_eq!(T::ALL.len(), T::NAMES.len());
            for (i, (s, label)) in T::ALL.iter().enumerate() {
                assert_eq!(T::parse(T::NAMES[i]), Some(*s));
                assert_eq!(s.label(), *label);
            }
        }
        named::<ContentTab>();
        named::<SettingsTab>();
    }

    #[test]
    fn the_shoulders_turn_the_pages_round_the_ends() {
        let turned = Page::turned;
        assert_eq!(turned(Page::Play, 1), Page::Content);
        assert_eq!(turned(Page::Play, -1), Page::Settings);
        assert_eq!(turned(Page::Settings, 1), Page::Play);
        assert_eq!(Page::ALL, crate::ui::shell::TABS.map(|(_, p)| p), "the top bar's order");
    }

    #[test]
    fn the_menu_cursor_stops_at_the_ends() {
        let play = MenuItem::Page(Page::Play);
        assert_eq!(play.moved(-1), play);
        assert_eq!(play.moved(1), MenuItem::Page(Page::Content));
        assert_eq!(MenuItem::Page(Page::Settings).moved(1), MenuItem::Exit);
        assert_eq!(MenuItem::Exit.moved(1), MenuItem::Exit);
    }
}

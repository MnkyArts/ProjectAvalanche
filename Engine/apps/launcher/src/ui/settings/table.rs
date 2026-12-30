use super::super::SettingsTab;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    Mode,
    Monitor,
    Resolution,
    WindowSize,
    RenderResolution,
    FindMonitors,
    VSync,
    FrameLimit,
    CustomLimit,
    PerfOverlay,
    Preset,
    ResolutionScale,
    AntiAliasing,
    TextureFiltering,
    ViewDistance,
    Shadows,
    Bloom,
    Particles,
    SnowTracks,
    LocalLights,
    PostProcessing,
    Sky,
    UiAntiAliasing,
    Music,
    MusicVolume,
    SoundEffects,
    EffectsVolume,
    ControlsShow,
    Binding(u8, u8),
    Pads,
    Language,
    RangeMovies,
    OpenMenus,
    ButtonIcons,
    Qol(u8),
    Profile(u16),
    NewProfile,
    ProfilesState,
    BackUp,
    Backup(u16),
    Account,
    DiscordStatus,
    GameLinks,
    DiscordJoin,
    Channel,
    CheckAtStart,
    SkipLauncher,
    Installed,
    PreviousVersion,
    CheckNow,
    Repair,
    Part(u8),
    ChangeParts,
    News,
    ReduceMotion,
    SetupOffer,
    InstallOffer,
    Uninstall,
    DataStatus,
    DiscImage,
    DataFolder,
    DataQuestion(u8),
    CheckRepair,
    TunerPack,
    AppFolder,
    PictureCache,
    File(u8),
    Picture(u8),
    GameLog,
    ShowCommands,
    Commands,
    Benchmark,
    Track,
    Drop,
    Rider,
    Lighting,
    ViewerText,
    BoostMeter,
    Subdivision,
    Shading,
    Wireframe,
    Launch,
    Links,
    Contacts,
    Licences,
    AiNote,
    Credit(u8, u8),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Button {
    pub label: String,
    pub enabled: bool,
    pub primary: bool,
}

impl Button {
    pub fn new(label: impl Into<String>) -> Self {
        Self { label: label.into(), enabled: true, primary: false }
    }

    pub fn enabled(self, enabled: bool) -> Self {
        Self { enabled, ..self }
    }

    pub fn primary(self) -> Self {
        Self { primary: true, ..self }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Control {
    None,
    Switch(bool),
    Segments { options: Vec<(String, bool)>, on: Option<usize> },
    Select { shown: String, options: Vec<String>, on: Option<usize> },
    Slider { fraction: f32, shown: String },
    Stepper { value: i64, min: i64, max: i64 },
    Mono(String),
    Buttons(Vec<Button>),
    Text { text: String, hint: String, max: usize, mono: bool, password: bool },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Input {
    Switch(bool),
    Pick(usize),
    Slide(Slide),
    Step(i64),
    Press(usize),
    Text(String),
    Submit,
    Cancel,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Slide {
    To(f32),
    Step(i32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub key: Key,
    pub name: String,
    pub desc: String,
    pub path: Option<String>,
    pub control: Control,
    pub original: bool,
    pub words: &'static str,
    pub enabled: bool,
    pub log: Option<String>,
}

impl Row {
    pub fn new(key: Key, name: impl Into<String>, desc: impl Into<String>, control: Control) -> Self {
        Self {
            key,
            name: name.into(),
            desc: desc.into(),
            path: None,
            control,
            original: false,
            words: "",
            enabled: true,
            log: None,
        }
    }

    pub fn original(self, is: bool) -> Self {
        Self { original: is, ..self }
    }

    pub fn words(self, words: &'static str) -> Self {
        Self { words, ..self }
    }

    pub fn path(self, path: impl Into<String>) -> Self {
        Self { path: Some(path.into()), ..self }
    }

    pub fn enabled(self, enabled: bool) -> Self {
        Self { enabled, ..self }
    }

    pub fn log(self, log: Option<String>) -> Self {
        Self { log, ..self }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub label: String,
    pub rows: Vec<Row>,
}

impl Group {
    pub fn new(label: impl Into<String>, rows: Vec<Row>) -> Self {
        Self { label: label.into(), rows }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    pub lead: String,
    pub notice: Option<String>,
    pub groups: Vec<Group>,
}

impl Table {
    pub fn new(lead: impl Into<String>, groups: Vec<Group>) -> Self {
        Self { lead: lead.into(), notice: None, groups }
    }

    pub fn notice(self, notice: Option<String>) -> Self {
        Self { notice, ..self }
    }

    pub fn rows(&self) -> impl Iterator<Item = &Row> {
        self.groups.iter().flat_map(|g| g.rows.iter())
    }
}

pub type Tables = Vec<(SettingsTab, Table)>;

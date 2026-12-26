use anyhow::Result;

use super::Template;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Program {
    Ffmpeg,
}

impl Program {
    pub const fn name(self) -> &'static str {
        match self {
            Program::Ffmpeg => "ffmpeg",
        }
    }

    pub fn check(self) -> Result<()> {
        match self {
            Program::Ffmpeg => crate::content::fmv::ffmpeg::check_ffmpeg(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Needs {
    pub data: bool,
    pub drop: bool,
    pub programs: &'static [Program],
}

const NOTHING: Needs = Needs { data: false, drop: false, programs: &[] };
const DATA: Needs = Needs { data: true, ..NOTHING };

#[derive(Clone, Copy, Debug)]
pub struct TemplateInfo {
    pub template: Template,
    pub description: &'static str,
    pub made: &'static str,
    pub needs: Needs,
}

pub const DEFAULT_TEMPLATE: Template = Template::TexturePack;

const fn row(template: Template, description: &'static str, made: &'static str, needs: Needs) -> TemplateInfo {
    TemplateInfo { template, description, made, needs }
}

pub static TEMPLATES: [TemplateInfo; 33] = [
    row(
        Template::TexturePack,
        "Texture overrides.",
        "a texture pack; add files to textures/ and name them in resource.toml",
        NOTHING,
    ),
    row(
        Template::Prop,
        "A game object: a glTF model (LODs, collision), its material.toml and object.toml.",
        "a prop: a starter box in models/, its material and object; replace the model, and switch on the [override] \
         line to draw it in a disc object's place",
        NOTHING,
    ),
    row(
        Template::Sky,
        "A cubemap sky (six faces) a patch of a disc lighting preset draws.",
        "a cubemap sky of six faces (skies/), drawn by a patch of the disc's sunny day preset",
        NOTHING,
    ),
    row(
        Template::Lighting,
        "A patch of a disc lighting preset.",
        "a patch of the disc's sunny day lighting preset (lighting/)",
        NOTHING,
    ),
    row(
        Template::Shader,
        "An object material with a shader hook (WGSL; client mods only).",
        "an object material with a shader hook (materials/, shaders/), in place of a chalet's walls",
        NOTHING,
    ),
    row(
        Template::Sound,
        "The board's carve voices replaced by a sample of the template's (sounds.toml).",
        "the board's carve voices replaced by a sample of the template's (sounds/)",
        NOTHING,
    ),
    row(
        Template::Music,
        "A playlist of one song added to the licensed soundtrack (music.toml).",
        "a playlist of one song added to the licensed soundtrack (music/)",
        NOTHING,
    ),
    row(
        Template::Character,
        "An added rider: a mannequin skinned to the riders' skeleton (read from your disc: --data), its record, \
         portrait.",
        "an added rider standing in for Elise: a mannequin skinned to the riders' skeleton (characters/), its record \
         and portrait",
        DATA,
    ),
    row(
        Template::Gear,
        "A suit (jacket and pants) skinned to the riders' skeleton, and its gear.toml.",
        "a suit (jacket and pants) skinned to the riders' skeleton, and its record (gear/)",
        DATA,
    ),
    row(
        Template::Board,
        "A board skinned to the board's joints, and its board.toml.",
        "a board skinned to the board's joints, and its record (boards/)",
        DATA,
    ),
    row(
        Template::Ui,
        "A screen of your own in place of the game's main menu (a movie with ActionScript).",
        "the main menu replaced by a screen of the template's own (ui/), with its calls",
        NOTHING,
    ),
    row(
        Template::Strings,
        "String tables (strings/<language>.toml): four of the game's strings (a menu's, the ride HUD's) and one of the \
         package's.",
        "four of the game's strings in English, three in German, one of the package's (strings/)",
        NOTHING,
    ),
    row(
        Template::Font,
        "A font of a few Greek, Cyrillic and Polish capitals, drawn where the game's fonts lack them.",
        "a font of a few Greek, Cyrillic and Polish capitals (fonts/), added as a fallback",
        NOTHING,
    ),
    row(
        Template::Script,
        "A client script: a gate course of the package's own markers, timed on the HUD, with the API's definitions.",
        "a client script: a gate course of markers with a timer drawn over the HUD (client/, lib/, markers/; the \
         API's type definitions in types/)",
        NOTHING,
    ),
    row(
        Template::Movie,
        "A movie of the template's own (a test card and a tone, encoded by FFmpeg: libaom-av1, libvorbis) in place of \
         the boot movie.",
        "the boot movie replaced by a test card and a tone of the template's (movies/)",
        Needs { programs: &[Program::Ffmpeg], ..NOTHING },
    ),
    row(
        Template::Data,
        "Patches of the game's data: a tuning patch, a scoring patch and an event patch (a survive drop's medal \
         distances), with a README.",
        "patches of the game's data (data/): a faster tuck, a longer combo link, and Mount Craddock's Headshot \
         survive drop with its medals at 250 m / 1 km / 2.5 km (its drop screen's targets and the medal a run \
         earns); README.md says how to export and check records",
        NOTHING,
    ),
    row(
        Template::Map,
        "A map of its own: a slope, a rail, a spawn, two checkpoints, the finish, a gate marker (map.toml, maps/).",
        "a map of its own (map.toml, maps/course.gltf): a slope, a rail, a spawn, two checkpoints, the finish, a gate \
         marker and a death volume; README.md says what each node is",
        NOTHING,
    ),
    row(
        Template::Layout,
        "A layout on a disc drop (--drop): the drop's start slots as the map's spawns, its world kept.",
        "its start slots as spawns (maps/layout.gltf)",
        Needs { data: true, drop: true, programs: &[] },
    ),
    row(
        Template::Gamemode,
        "A gamemode: a race on the map template against the clock for medals (gamemode.toml, with the map).",
        "a gamemode (gamemodes/gully_race.toml) racing the map template's course (map.toml, maps/course.gltf) against \
         gold, silver and bronze times; README.md says what a gamemode states",
        NOTHING,
    ),
    row(
        Template::Anim,
        "A clip of the riders' body (a glTF animation and its anim.toml) in place of the carve noise.",
        "a clip in place of the carve noise (anims/): a sway of the spine, neck, head and arms; README.md says how to \
         export, animate and check clips",
        NOTHING,
    ),
    row(
        Template::Trick,
        "An added trick: its record, its clip (a glTF animation and its anim.toml) and its names.",
        "an added trick on up-up in the Indy's places (tricks/, anims/, strings/): the Air Walk, 1300 points; \
         README.md says what a trick carries",
        NOTHING,
    ),
    row(
        Template::Scoreboard,
        "A server resource: a scoreboard of server and client scripts (a remote event round trip, a console command).",
        "a server resource: a scoreboard kept by the server (server/) and drawn by every player (client/), a remote \
         event round trip, the console command `scoreboard`; README.md says how a server runs it",
        NOTHING,
    ),
    row(
        Template::Menu,
        "A client script at API level 2: a menu page of its own, settings on the Mods page, an action the player \
         binds, the speed over the ride, with the level-2 definitions.",
        "a client script at API level 2 (client/init.luau): a menu page of its own, its settings on the Mods page, an \
         action the player binds, the speed over the ride; the level-2 definitions in types/, README.md says how to \
         check them",
        NOTHING,
    ),
    row(
        Template::TerrainShader,
        "A terrain material's override (the Rockies' rock) naming a shader hook (WGSL; client mods only).",
        "a terrain material's override with a shader hook (materials/, shaders/): the Rockies' rock tinted towards \
         ice on the steep faces",
        NOTHING,
    ),
    row(
        Template::MidgroundShader,
        "A mid-ground material's override (the Rockies' mountains) with a shader hook.",
        "a mid-ground material's override with a shader hook (materials/, shaders/): the Rockies' mountains' western \
         faces tinted with a dusk red",
        NOTHING,
    ),
    row(
        Template::ParticlesShader,
        "A patch of a particle system (the board's carve spray on packed snow) naming a shader hook.",
        "a patch of the board's packed-snow carve spray naming a shader hook (particles/, shaders/): a warm spray",
        NOTHING,
    ),
    row(
        Template::PostShader,
        "A patch of a post-FX preset (the sunny day's) naming a shader hook.",
        "a patch of the sunny day's post-FX preset naming a shader hook (postfx/, shaders/): a vignette and more \
         contrast",
        NOTHING,
    ),
    row(
        Template::UiShader,
        "The UI's shader hook (the menus' and the HUD's fills), named by the manifest.",
        "the UI's shader hook (shaders/), named by the manifest: the fills tinted ice blue",
        NOTHING,
    ),
    row(
        Template::GhostShader,
        "The rival ghosts' material override (ghost_character_mat) naming a shader hook.",
        "the rival ghosts' material override naming a shader hook (materials/, shaders/): an ember rim and a scan line \
         on the hologram",
        NOTHING,
    ),
    row(
        Template::GeotagShader,
        "The geotags' material override (the three tiers' sphere materials) naming a shader hook.",
        "the geotags' material override naming a shader hook (materials/, shaders/): gold rings rising on the spheres",
        NOTHING,
    ),
    row(
        Template::RibbonShader,
        "The racers' trails' shader hook, named by the manifest.",
        "the trails' shader hook (shaders/), named by the manifest: a white core and pulses running towards the racer",
        NOTHING,
    ),
    row(
        Template::GlobeShader,
        "The front end's earth's material override (fe_globe_earth_mat) naming a shader hook.",
        "the front end's earth's material override naming a shader hook (materials/, shaders/): city lights on the land \
         and a cooler sea",
        NOTHING,
    ),
    row(
        Template::GameScript,
        "An override of one of the game's own Lua scripts (scripts/default_global_objectives): an objective of its own \
         at every level's start.",
        "an override of the game's scripts/default_global_objectives.lua (scripts/): an objective of its own at every \
         level's start; README.md says how to find, export and check the game's scripts",
        NOTHING,
    ),
];

impl Template {
    pub fn info(self) -> &'static TemplateInfo {
        &TEMPLATES[self as usize]
    }

    pub fn from_name(name: &str) -> Option<Template> {
        TEMPLATES.iter().map(|t| t.template).find(|t| t.name() == name)
    }
}

pub fn list_lines() -> Vec<String> {
    let width = TEMPLATES.iter().map(|t| t.template.name().len()).max().unwrap_or(0) + " (default)".len();
    TEMPLATES
        .iter()
        .map(|t| {
            let mut name = t.template.name().to_string();
            if t.template == DEFAULT_TEMPLATE {
                name += " (default)";
            }
            let mut needs: Vec<&str> = Vec::new();
            if t.needs.data {
                needs.push("--data");
            }
            if t.needs.drop {
                needs.push("--drop");
            }
            needs.extend(t.needs.programs.iter().map(|p| p.name()));
            let needs = if needs.is_empty() { String::new() } else { format!(" [needs {}]", needs.join(", ")) };
            format!("{name:width$}  {}{needs}", t.description)
        })
        .collect()
}

pub fn list_json() -> String {
    let templates: Vec<serde_json::Value> = TEMPLATES
        .iter()
        .map(|t| {
            serde_json::json!({
                "name": t.template.name(),
                "description": t.description,
                "data": t.needs.data,
                "drop": t.needs.drop,
                "programs": t.needs.programs.iter().map(|p| p.name()).collect::<Vec<_>>(),
            })
        })
        .collect();
    let document = serde_json::json!({
        "version": super::report::JSON_VERSION,
        "default": DEFAULT_TEMPLATE.name(),
        "templates": templates,
    });
    format!("{document:#}")
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::super::{Template, new_package};
    use super::{DEFAULT_TEMPLATE, Program, TEMPLATES, list_json, list_lines};

    #[test]
    fn the_table_is_every_template_in_order() {
        assert_eq!(TEMPLATES.len(), Template::GameScript as usize + 1);
        for (i, t) in TEMPLATES.iter().enumerate() {
            assert_eq!(t.template as usize, i, "{}", t.template.name());
            assert_eq!(Template::from_name(t.template.name()), Some(t.template));
            assert!(!t.description.is_empty() && !t.made.is_empty(), "{}", t.template.name());
        }
        assert_eq!(Template::from_name("texture pack"), None);
    }

    #[test]
    fn a_template_without_what_it_needs_is_refused_and_leaves_nothing() {
        let out = std::env::temp_dir().join(format!("ssx-template-needs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&out);
        for t in TEMPLATES.iter().filter(|t| t.needs.data || t.needs.drop) {
            let name = format!("t-{}", t.template.name());
            let e = new_package(&name, t.template, &out, Path::new("")).unwrap_err().to_string();
            if t.needs.drop {
                assert!(e.contains("--drop"), "{}: {e}", t.template.name());
            }
            assert!(!out.join(&name).exists(), "{}", t.template.name());
        }
        let _ = std::fs::remove_dir_all(&out);
    }

    #[test]
    fn the_json_list_is_the_table() {
        let v: serde_json::Value = serde_json::from_str(&list_json()).unwrap();
        assert_eq!(v["version"], 1);
        assert_eq!(v["default"], DEFAULT_TEMPLATE.name());
        let listed = v["templates"].as_array().unwrap();
        assert_eq!(listed.len(), TEMPLATES.len());
        for (j, t) in listed.iter().zip(&TEMPLATES) {
            assert_eq!(j.as_object().unwrap().len(), 5, "{j}");
            assert_eq!(j["name"], t.template.name());
            assert_eq!(j["description"], t.description);
            assert_eq!(j["data"], t.needs.data);
            assert_eq!(j["drop"], t.needs.drop);
            let programs: Vec<&str> = j["programs"].as_array().unwrap().iter().map(|p| p.as_str().unwrap()).collect();
            assert_eq!(programs, t.needs.programs.iter().map(|p| p.name()).collect::<Vec<_>>());
        }
        let by_name = |n: &str| listed.iter().find(|j| j["name"] == n).unwrap();
        assert_eq!(
            (by_name("character")["data"].as_bool(), by_name("character")["drop"].as_bool()),
            (Some(true), Some(false))
        );
        assert_eq!(
            (by_name("layout")["data"].as_bool(), by_name("layout")["drop"].as_bool()),
            (Some(true), Some(true))
        );
        assert_eq!(by_name("movie")["programs"], serde_json::json!([Program::Ffmpeg.name()]));
        assert_eq!(by_name("texture-pack")["programs"], serde_json::json!([]));
    }

    #[test]
    fn the_list_lines_name_the_default_and_the_needs() {
        let lines = list_lines();
        assert_eq!(lines.len(), TEMPLATES.len());
        for (line, t) in lines.iter().zip(&TEMPLATES) {
            assert!(line.starts_with(t.template.name()) && line.contains(t.description), "{line}");
            assert_eq!(line.contains("(default)"), t.template == DEFAULT_TEMPLATE, "{line}");
        }
        assert!(lines[Template::Layout as usize].ends_with("[needs --data, --drop]"));
        assert!(lines[Template::Movie as usize].ends_with("[needs ffmpeg]"));
        assert!(lines[Template::Prop as usize].ends_with('.'));
    }
}

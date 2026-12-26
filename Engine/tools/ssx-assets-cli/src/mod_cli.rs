use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use clap::Subcommand;
use clap::builder::TypedValueParser;
use ssx_modtool::content::modtool::{DEFAULT_TEMPLATE, TEMPLATES, Template};

fn template_parser() -> impl TypedValueParser<Value = Template> {
    clap::builder::PossibleValuesParser::new(
        TEMPLATES.iter().map(|t| clap::builder::PossibleValue::new(t.template.name()).help(t.description)),
    )
    .try_map(|name: String| Template::from_name(&name).ok_or("not a template"))
}

/// How `mod check` writes its report.
#[derive(Clone, Copy, Debug, clap::ValueEnum)]
pub enum FormatArg {
    Human,
    Json,
}

/// A script side.
#[derive(Clone, Copy, Debug, clap::ValueEnum)]
pub enum SideArg {
    Client,
    Server,
}

/// What `mod check` and `mod pack` check against.
#[derive(clap::Args)]
pub struct CheckArgs {
    /// The data folder `ssx-assets setup` made (`big/`, `disc/`; its `content.tsv` is made when missing); default: the
    /// one the launcher set up.
    #[arg(long)]
    data: Option<PathBuf>,
    /// A package folder the package requires that is not installed (repeatable).
    #[arg(long, value_name = "DIR")]
    with: Vec<PathBuf>,
    /// The largest texture side the package may use (the game's cap is 4096).
    #[arg(long, default_value_t = 4096, value_parser = clap::value_parser!(u32).range(1..=4096))]
    max_texture_side: u32,
    /// The shader hooks' composition check (`ssx-shader-check`; default: beside this program).
    #[arg(long, value_name = "FILE")]
    shader_check: Option<PathBuf>,
    /// The scripts' check (`ssx-script-check`; default: beside this program).
    #[arg(long, value_name = "FILE")]
    script_check: Option<PathBuf>,
    /// The maps' start check (`ssx-map-check`; default: beside this program): each map loaded under each of its modes
    /// as a ride and a server start it.
    #[arg(long, value_name = "FILE")]
    map_check: Option<PathBuf>,
    /// The DLC folder whose packages are mounted above the disc as the game mounts them, so their ids are the base
    /// game's too (a DLC rider's portraits, its outfits, a DLC track); default: `<app dir>/DLC`, where the launcher's
    /// DLC page installs them.
    #[arg(long, value_name = "DIR")]
    dlc: Option<PathBuf>,
}

impl CheckArgs {
    fn data(&self) -> PathBuf {
        self.data.clone().unwrap_or_else(ssx_assets::setup::launcher_data_dir)
    }

    fn dlc(&self, app: &Path) -> Option<PathBuf> {
        crate::dlc_dir(self.dlc.clone(), Some(app))
    }
}

#[derive(Subcommand)]
pub enum ModCommand {
    /// A package skeleton `<out>/<name>/` with a commented `resource.toml` and its template's folders (the gamemode
    /// template: a map and a race with medals on it).
    New {
        /// The package's name, also its namespace (lower case a-z, 0-9, `_`, `.`, `-`).
        #[arg(required_unless_present = "list")]
        name: Option<String>,
        #[arg(long, value_parser = template_parser(), default_value = DEFAULT_TEMPLATE.name())]
        template: Template,
        #[arg(long, default_value = ".")]
        out: PathBuf,
        /// The data folder `ssx-assets setup` made: the character, gear and board templates read the riders' skeleton
        /// from it (default: the one the launcher set up).
        #[arg(long)]
        data: Option<PathBuf>,
        /// The layout template's disc drop: `ssx:drop/<ui_drop name>` or the name (`ssx-assets content ids --kind
        /// drop`).
        #[arg(long)]
        drop: Option<String>,
        /// Lists the templates instead (in order: the name, what it lays out, what it needs) and makes nothing.
        #[arg(long, conflicts_with_all = ["name", "template", "out", "data", "drop"])]
        list: bool,
        /// How `--list` is written: `human` (a line a template) or `json` (one JSON document on stdout: the default
        /// template and every template's name, description, `data`, `drop` and `programs`; `modding.md` §12).
        #[arg(long, value_enum, conflicts_with = "name")]
        format: Option<FormatArg>,
    },
    /// Checks a package folder or a packed `.zip` (read as `mod install` reads it: its content index compared, every
    /// finding at its path inside the archive): the manifest, every file it names (decoded under the caps), ids against
    /// the base game and required packages, no disc or exported bytes; every problem with its file and line; exits 1
    /// on an error.
    /// Luau scripts are compiled and their `require`s resolved by `ssx-script-check`, and each map is loaded under each
    /// of its modes as a ride and a server start it by `ssx-map-check` (both beside this program).
    Check {
        dir: PathBuf,
        /// How the report is written: `human` (a line a finding, then a summary) or `json` (one JSON document on
        /// stdout: the package, every finding with its severity, file, line, column, message and content id, the counts,
        /// the archive; `modding.md` §12). The exit status is the same.
        #[arg(long, value_enum, default_value = "human")]
        format: FormatArg,
        #[command(flatten)]
        check: CheckArgs,
    },
    /// Lists every entry of a package folder or `.zip` as the port reads it: its path, what it is read as (`kind`), the
    /// id it is the file of, what names it (the manifest's line, the record, the pattern group or the format's rule),
    /// its state (file, folder, link, other, refused), why it is refused or ignored, its size. The package is checked as
    /// `mod check` checks it and the exit status is the check's.
    Tree {
        package: PathBuf,
        /// How the tree is written: `human` (a line an entry, then the check's summary) or `json` (one JSON document on
        /// stdout: the package, its namespace, every entry with `path`, `kind`, `id`, `id_source`, `state`, `problem`,
        /// `bytes`; `modding.md` §12).
        #[arg(long, value_enum, default_value = "human")]
        format: FormatArg,
        #[command(flatten)]
        check: CheckArgs,
    },
    /// Writes the package's own luau-lsp definitions into `<dir>/types/` (`ssx-api<level>-<side>.d.luau`): the API of
    /// its level with the functions its `[permissions]` open, made by `ssx-script-check` (beside this program).
    Defs {
        dir: PathBuf,
        /// A side to write (repeatable; default: the sides the package's `[scripts]` name).
        #[arg(long, value_enum)]
        side: Vec<SideArg>,
        /// The helper (`ssx-script-check`; default: beside this program).
        #[arg(long, value_name = "FILE")]
        script_check: Option<PathBuf>,
    },
    /// Packs a package folder that passes `mod check` into a deterministic `.zip` with a content index.
    Pack {
        dir: PathBuf,
        /// The archive (default `<name>-<version>.zip` beside the folder).
        #[arg(long)]
        out: Option<PathBuf>,
        #[command(flatten)]
        check: CheckArgs,
    },
    /// Installs a package (`.zip` or folder) into `<app dir>/Mods/` and enables it in `mods.toml`.
    Install {
        package: PathBuf,
        /// Replace an installed package of the same name (its folder is deleted).
        #[arg(long)]
        replace: bool,
        /// List it in `mods.toml` switched off.
        #[arg(long)]
        disabled: bool,
    },
    /// Clears what a profile keeps of an installed package (`launcher.md` "Mods", the Mods page's Reset progress…):
    /// its entries of `ssxvprofile.mods.toml` and its scripts' per-profile values — Progress (scores, medals, attempts,
    /// drop states, visits, records, opener marks, script values), and with `--items` also Unlocks and items (riders'
    /// unlocks and stats, owned items, a disc rider's equipped item of it, its run-time items). The file is kept as
    /// `….before-reset<n>` (the newest three); the disc save is never written, credits spent are not returned. Refused
    /// while a game plays the profile.
    Reset {
        /// The package: an installed package's name or a package folder.
        package: String,
        /// The profile: its id (`Profiles/<id>`) or `active`.
        #[arg(long)]
        profile: String,
        /// Also clear its unlocks and items.
        #[arg(long)]
        items: bool,
        /// Only show what it would clear.
        #[arg(long)]
        dry_run: bool,
    },
    /// Exports your own ghost of an added event (the run kept beside your save, `<save>.mods.ghosts`) into the event's
    /// package as a rival: `ghosts/<name>.bin`, its `[add]` entry `<package>:ghost/<name>` and a row of the event's
    /// `rivals`. The package is checked with it (as `mod check`) and every file put back on an error.
    Rival {
        /// The package folder; the event is one of its `[add]` entries.
        dir: PathBuf,
        /// The event (`<package>:event/<path>`).
        event: String,
        /// Your profile's save file (`.mods.ghosts` beside it).
        #[arg(long)]
        save: PathBuf,
        /// The replay's name (`ghosts/<name>.bin`).
        #[arg(long)]
        name: String,
        /// The rival's rider: a `character` record's name (`griff`, `elise`, …).
        #[arg(long)]
        character: String,
        /// The rival's catch-up curve: a `bot_catchup` record's name (the race rows' `none`).
        #[arg(long, default_value = "none")]
        catchup: String,
        /// The start slot (`startingidx`): one of the map's spawns.
        #[arg(long, default_value_t = 0)]
        start: u32,
        /// The row written (default: a new one after the last).
        #[arg(long)]
        row: Option<usize>,
        /// Replace an existing replay file or row.
        #[arg(long)]
        force: bool,
        #[command(flatten)]
        check: CheckArgs,
    },
}

fn print_findings(dir: &Path, report: &ssx_modtool::content::modtool::check::Report) -> usize {
    use ssx_modtool::content::modtool::report;
    for f in &report.checked.findings {
        println!("{}", report::human_line(dir, f));
    }
    if let Some(line) = report::human_archive(report) {
        println!("{line}");
    }
    println!("{}", report::human_summary(report));
    report.checked.errors()
}

impl ModCommand {
    fn writes_app_folder(&self) -> bool {
        matches!(self, ModCommand::Install { .. } | ModCommand::Reset { .. })
    }
}

pub fn run_mod(command: ModCommand) -> Result<()> {
    use ssx_modtool::content::modtool::{self, check};
    let app = if command.writes_app_folder() {
        ssx_assets::app_folder::checked()
    } else {
        ssx_assets::app_folder::resolved()
    }?
    .path
    .clone();
    fn options<'a>(a: &'a CheckArgs, app: &'a Path, data: &'a Path, dlc: Option<&'a Path>) -> check::CheckOptions<'a> {
        let texture_limits = ssx_content::texture::Limits { max_side: a.max_texture_side, ..Default::default() };
        check::CheckOptions {
            data,
            app_dir: app,
            with: &a.with,
            texture_limits,
            shader_check: a.shader_check.as_deref(),
            script_check: a.script_check.as_deref(),
            map_check: a.map_check.as_deref(),
            dlc,
        }
    }
    match command {
        ModCommand::New { name, template, out, data, drop, list, format } => {
            if list {
                match format.unwrap_or(FormatArg::Human) {
                    FormatArg::Human => modtool::templates::list_lines().iter().for_each(|l| println!("{l}")),
                    FormatArg::Json => println!("{}", modtool::templates::list_json()),
                }
                return Ok(());
            }
            let Some(name) = name else { anyhow::bail!("mod new needs the package's name (or --list)") };
            let data = data.unwrap_or_else(ssx_assets::setup::launcher_data_dir);
            let info = template.info();
            let shown =
                |p: &Path| ssx_core::text::shown_max(&p.to_string_lossy(), ssx_core::text::PATH_CHARS).to_string();
            match (info.needs.drop, drop) {
                (true, Some(drop)) => {
                    let root = modtool::new_layout(&name, &drop, &out, &data)?;
                    println!("{}: a layout on {}: {}", shown(&root), ssx_core::text::shown(&drop), info.made);
                    return Ok(());
                }
                (true, None) => anyhow::bail!("--template {} needs --drop <ui_drop name>", template.name()),
                (false, Some(_)) => anyhow::bail!("--drop is for a template on a disc drop (--template layout)"),
                (false, None) => {}
            }
            let root = modtool::new_package(&name, template, &out, &data)?;
            println!("{}: {}", shown(&root), info.made);
        }
        ModCommand::Check { dir, format, check } => {
            if let FormatArg::Json = format {
                modtool::report::json_package(&dir).map_err(anyhow::Error::msg)?;
            }
            let (data, dlc) = (check.data(), check.dlc(&app));
            let opts = options(&check, &app, &data, dlc.as_deref());
            let report = if modtool::reads_as_archive(&dir)? {
                check::check_archive(&dir, &opts)?
            } else {
                check::check(&dir, &opts)?
            };
            let errors = match format {
                FormatArg::Human => print_findings(&dir, &report),
                FormatArg::Json => {
                    let document = modtool::report::json_document(&dir, &report).map_err(anyhow::Error::msg)?;
                    println!("{document}");
                    report.checked.errors()
                }
            };
            if errors > 0 {
                anyhow::bail!(
                    "{}: {errors} errors",
                    ssx_core::text::shown_max(&dir.to_string_lossy(), ssx_core::text::PATH_CHARS)
                );
            }
        }
        ModCommand::Tree { package, format, check } => {
            if let FormatArg::Json = format {
                modtool::report::json_package(&package).map_err(anyhow::Error::msg)?;
            }
            let tree =
                modtool::tree::tree(&package, &options(&check, &app, &check.data(), check.dlc(&app).as_deref()))?;
            match format {
                FormatArg::Human => modtool::tree::human_lines(&tree).iter().for_each(|l| println!("{l}")),
                FormatArg::Json => {
                    let document = modtool::tree::json_document(&package, &tree).map_err(anyhow::Error::msg)?;
                    println!("{document}");
                }
            }
            let errors = tree.report.checked.errors();
            if errors > 0 {
                anyhow::bail!(
                    "{}: {errors} errors",
                    ssx_core::text::shown_max(&package.to_string_lossy(), ssx_core::text::PATH_CHARS)
                );
            }
        }
        ModCommand::Defs { dir, side, script_check } => {
            let sides: Vec<modtool::defs::Side> = side
                .iter()
                .map(|s| match s {
                    SideArg::Client => modtool::defs::Side::Client,
                    SideArg::Server => modtool::defs::Side::Server,
                })
                .collect();
            for path in modtool::defs::write_defs(&dir, &sides, script_check.as_deref())? {
                println!("{}", ssx_core::text::shown_max(&path.to_string_lossy(), ssx_core::text::PATH_CHARS));
            }
        }
        ModCommand::Pack { dir, out, check } => {
            let (report, packed) = modtool::pack::pack(
                &dir,
                out.as_deref(),
                &options(&check, &app, &check.data(), check.dlc(&app).as_deref()),
            )?;
            let errors = print_findings(&dir, &report);
            let shown =
                |p: &Path| ssx_core::text::shown_max(&p.to_string_lossy(), ssx_core::text::PATH_CHARS).to_string();
            let Some(p) = packed else { anyhow::bail!("{}: {errors} errors: not packed", shown(&dir)) };
            println!(
                "{}: {} files, {} bytes packed into {} bytes, BLAKE3 {}",
                shown(&p.zip),
                p.files,
                p.bytes,
                p.size,
                p.hash
            );
        }
        ModCommand::Rival { dir, event, save, name, character, catchup, start, row, force, check } => {
            let event: ssx_content::ContentId = event.parse().map_err(|e| anyhow::anyhow!("{event:?}: {e}"))?;
            let x = modtool::rival::RivalExport {
                dir: &dir,
                save: &save,
                event: &event,
                name: &name,
                character: &character,
                catchup: &catchup,
                starting_idx: start,
                row,
                force,
            };
            let exported =
                modtool::rival::export(&x, &options(&check, &app, &check.data(), check.dlc(&app).as_deref()))?;
            print_findings(&dir, &exported.report);
            let Some(done) = exported.kept else {
                anyhow::bail!(
                    "mod check finds {} errors in the package with the rival: nothing is kept",
                    exported.errors
                )
            };
            println!("{}", ssx_core::text::Text::new(done));
        }
        ModCommand::Reset { package, profile, items, dry_run } => reset(&app, &package, &profile, items, dry_run)?,
        ModCommand::Install { package, replace, disabled } => {
            use ssx_assets::app_folder::backup::{self, Before};
            if let Before::Made(made) = backup::before_start(&app).map_err(|e| {
                anyhow::anyhow!("your saves and settings could not be copied to a backup first, nothing was done: {e}")
            })? {
                let dir = backup::BACKUPS_DIR;
                println!("your saves and settings (version {}) were copied to {dir}/{}", made.version(), made.name);
            }
            let done = modtool::install(&package, &app, replace, disabled)?;
            for line in modtool::install_report(&done, &app) {
                println!("{}", ssx_core::text::Text::new(line));
            }
            if let Some((_, aside)) = &done.previous {
                std::fs::remove_dir_all(aside).with_context(|| format!("deleting {}", aside.display()))?;
                println!(
                    "deleted the replaced version ({})",
                    ssx_core::text::shown_max(&aside.to_string_lossy(), ssx_core::text::PATH_CHARS)
                );
            }
        }
    }
    Ok(())
}

fn reset(app: &Path, package: &str, profile: &str, items: bool, dry_run: bool) -> Result<()> {
    use ssx_assets::profiles::reset::{self, Group, Groups, Owner};
    use ssx_assets::profiles::{ProfileId, Store};
    let shown_path = |p: &Path| ssx_core::text::shown_max(&p.to_string_lossy(), ssx_core::text::PATH_CHARS).to_string();
    let (_, rows) = ssx_assets::content::mods::scan(app);
    let installed = rows.iter().filter_map(|r| r.package.as_ref().ok()).find(|m| m.resource.name == package);
    let manifest = match installed {
        Some(m) => m.clone(),
        None => {
            let dir = Path::new(package);
            if !dir.is_dir() {
                anyhow::bail!(
                    "{}: no installed package of that name, and no package folder",
                    ssx_core::text::quoted_max(package, 64)
                );
            }
            ssx_content::PackageSource::open(dir).map(|p| p.manifest).map_err(|e| anyhow::anyhow!("{e}"))?
        }
    };
    let owner = Owner::of(&manifest);
    let store = Store::new(app);
    let list = store.read().map_err(|e| anyhow::anyhow!("{e}"))?.context("no profiles yet")?;
    let id = match profile {
        "active" => list.active.clone(),
        p => ProfileId::parse(p).with_context(|| format!("{}: not a profile id", ssx_core::text::quoted_max(p, 64)))?,
    };
    let name = list.get(&id).with_context(|| format!("no profile {id} in the list"))?.name.clone();
    let groups = Groups { progress: true, unlocks: items };
    let namespaces: Vec<&str> = owner.namespaces.iter().map(String::as_str).collect();
    println!(
        "{} ({}) in the profile {} ({id})",
        owner.name,
        namespaces.join(", "),
        ssx_core::text::shown(name.as_deref().unwrap_or("no name yet"))
    );
    for (what, rule) in reset::RULES {
        println!("  {what}: {rule}");
    }
    let plan = reset::preview(&store.save_path(&id), &owner, groups).map_err(|e| anyhow::anyhow!("{e}"))?;
    for g in [Group::Progress, Group::Unlocks].into_iter().filter(|&g| g != Group::Unlocks || items) {
        println!("{}: {}", g.title(), plan.counts(g));
        for (entry, fields) in reset::by_entry(&plan, g) {
            println!("  {entry}: {}", fields.join(", "));
        }
        if g == Group::Unlocks {
            plan.items.iter().for_each(|i| println!("  {i}: a run-time item"));
        } else {
            plan.scripts.iter().for_each(|f| println!("  {}: script values", shown_path(f)));
        }
    }
    if dry_run {
        return Ok(());
    }
    let done = reset::reset(&store, &id, &owner, groups).map_err(|e| anyhow::anyhow!("{e}"))?;
    for line in reset::report(&done) {
        println!("{}", ssx_core::text::Text::new(line));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use clap::{CommandFactory, Parser};

    use super::{DEFAULT_TEMPLATE, FormatArg, ModCommand, Template};

    #[derive(Parser)]
    struct Cli {
        #[command(subcommand)]
        command: ModCommand,
    }

    fn parse(args: &[&str]) -> Result<ModCommand, clap::Error> {
        Cli::try_parse_from(std::iter::once("mod").chain(args.iter().copied())).map(|c| c.command)
    }

    #[test]
    fn mod_new_takes_a_name_or_the_list() {
        Cli::command().debug_assert();
        let ModCommand::New { name, template, list, format, .. } = parse(&["new", "x"]).unwrap() else { panic!() };
        assert_eq!((name.as_deref(), template, list, format.is_none()), (Some("x"), DEFAULT_TEMPLATE, false, true));
        let ModCommand::New { template, .. } = parse(&["new", "x", "--template", "movie"]).unwrap() else { panic!() };
        assert_eq!(template, Template::Movie);
        let ModCommand::New { name, list, format, .. } = parse(&["new", "--list", "--format", "json"]).unwrap() else {
            panic!()
        };
        assert!(name.is_none() && list && matches!(format, Some(FormatArg::Json)));
        assert!(matches!(parse(&["new", "--list"]), Ok(ModCommand::New { list: true, format: None, .. })));
        for refused in [
            &["new"][..],
            &["new", "x", "--list"],
            &["new", "--list", "--template", "prop"],
            &["new", "x", "--format", "json"],
            &["new", "x", "--template", "texture_pack"],
        ] {
            assert!(parse(refused).is_err(), "{refused:?}");
        }
    }

    #[test]
    fn mod_reset_takes_a_package_and_a_profile() {
        let ModCommand::Reset { package, profile, items, dry_run } =
            parse(&["reset", "neon", "--profile", "active"]).unwrap()
        else {
            panic!()
        };
        assert_eq!((package.as_str(), profile.as_str(), items, dry_run), ("neon", "active", false, false));
        let all = parse(&["reset", "neon", "--profile", "0123456789abcdef", "--items", "--dry-run"]);
        assert!(matches!(all, Ok(ModCommand::Reset { items: true, dry_run: true, .. })));
        assert!(parse(&["reset", "neon"]).is_err(), "a profile is named");
    }

    #[test]
    fn install_and_reset_take_the_folder_as_a_writer() {
        let writes = |args: &[&str]| parse(args).unwrap().writes_app_folder();
        assert!(writes(&["install", "x.zip"]) && writes(&["install", "pkg", "--replace", "--disabled"]));
        assert!(writes(&["reset", "neon", "--profile", "active"]));
        assert!(writes(&["reset", "neon", "--profile", "active", "--dry-run"]));
        for reader in [&["check", "pkg"][..], &["tree", "pkg"], &["defs", "pkg"], &["pack", "pkg"], &["new", "x"]] {
            assert!(!writes(reader), "{reader:?}");
        }
    }
}

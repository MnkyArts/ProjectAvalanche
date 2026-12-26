use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use memmap2::Mmap;
use ssx_assets::texture::{self, DxnExport};
use ssx_formats::big::{BigArchive, BigEntry};
use ssx_formats::chunk;
use ssx_formats::xpr::{ResourceKind, XprFile};

mod mod_cli;
mod model_cli;
mod texture_cli;
use mod_cli::{ModCommand, run_mod};

#[derive(Parser)]
#[command(version = ssx_core::build::shown(), about = "SSX (2012) asset pipeline")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// List the members of an archive.
    List {
        archive: PathBuf,
        #[arg(long)]
        filter: Option<String>,
    },
    /// Extract (and decompress) members to `<out>/<archive stem>/<member path>`.
    Extract {
        archives: Vec<PathBuf>,
        #[arg(long)]
        out: PathBuf,
        #[arg(long)]
        filter: Option<String>,
    },
    /// Load a track's terrain and print statistics.
    TrackInfo { dir: PathBuf },
    /// Print the objects placed on a track (instances, LOD meshes, materials) and check them.
    TrackObjects {
        track: String,
        /// The extracted archive root (default: `big/` of the game data folder the launcher set up).
        #[arg(long)]
        big: Option<PathBuf>,
        /// Print every object, not just the summary.
        #[arg(long)]
        verbose: bool,
        /// The installed DLC packages' folder: a DLC track's own vaults and objects (`japan1101`, `rockies0706`).
        #[arg(long)]
        dlc: Option<PathBuf>,
    },
    /// Print a track's drops and their lighting presets (`ge_globallightingparams`), from the vaults.
    TrackLighting {
        track: String,
        /// The extracted archive root (default: `big/` of the game data folder the launcher set up).
        #[arg(long)]
        big: Option<PathBuf>,
        /// Print every parameter of each preset, not just the summary.
        #[arg(long)]
        verbose: bool,
    },
    /// Print a rider's outfit (vault chain, parts, skins, rig) and check the bind-pose skinning;
    /// `--clips` also binds the ride mode's clips to the rig.
    Character {
        /// `character` collection, e.g. `alex`.
        #[arg(default_value = ssx_assets::character::DEFAULT_CHARACTER)]
        name: String,
        /// Track whose vaults resolve the materials.
        #[arg(long, default_value = "alps0101")]
        track: String,
        /// The extracted archive root (default: `big/` of the game data folder the launcher set up).
        #[arg(long)]
        big: Option<PathBuf>,
        #[arg(long)]
        clips: bool,
    },
    /// Print the terrain material of every `.subd` file of a track, from the vaults.
    TrackMaterials {
        /// Track name, e.g. `alps0101`.
        track: String,
        /// The extracted archive root (default: `big/` of the game data folder the launcher set up).
        #[arg(long)]
        big: Option<PathBuf>,
    },
    /// Write a TSV manifest of every member: archive, path, hash, stored size,
    /// container, decompressed size and the first four payload bytes.
    Manifest {
        archives: Vec<PathBuf>,
        #[arg(long)]
        out: PathBuf,
    },
    /// Decrypt and decompress a XEX into its memory image (`<pe name>.bin`,
    /// loaded at the XEX load address) plus section and import tables.
    XexDump {
        xex: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
    /// Print the collections of an AttribSys vault (`.vlt` + `.bin`) with
    /// recovered names and decoded values; classes come from the schema vault.
    VaultDump {
        vlt: PathBuf,
        /// `attribdb_schema.vlt` (default: found next to the vault or under `<ancestor>/bootcache/`).
        #[arg(long)]
        schema: Option<PathBuf>,
        /// Further vaults, loaded to resolve references.
        #[arg(long)]
        with: Vec<PathBuf>,
        /// Extra name sources for the FNV-1 dictionary (e.g. the executable image).
        #[arg(long)]
        strings: Vec<PathBuf>,
        /// Only these collections (name or 8-digit hex key).
        #[arg(long)]
        collection: Vec<String>,
        /// Only collections of this class (name or hex); also prints the class definition.
        #[arg(long)]
        class: Option<String>,
        /// Also print referenced collections, this many levels deep.
        #[arg(long, default_value_t = 0)]
        depth: usize,
        #[arg(long)]
        json: Option<PathBuf>,
    },
    /// One line per texture: name, type, format, size, mip levels, tiling,
    /// endian swap and pitch.
    XprInfo { files: Vec<PathBuf> },
    /// Decode textures to `<out>/<file stem>[_face<f>][_mip<n>].png`.
    XprPng {
        files: Vec<PathBuf>,
        #[arg(long)]
        out: PathBuf,
        /// Also write mip levels 1 and up.
        #[arg(long)]
        all_mips: bool,
        /// DXN (BC5): reconstruct the normal's Z into blue instead of writing 0.
        #[arg(long)]
        normal_z: bool,
    },
    /// Resolve post-FX presets (`attribdb.vlt`, class `postfx`) and build their
    /// colour-cube LUTs; without names, checks every preset a `ge_drop` names.
    Postfx {
        /// Preset names (e.g. `dusk_orange_postfx`); default: all used by drops.
        presets: Vec<String>,
        /// The extracted archive root (default: `big/` of the game data folder the launcher set up).
        #[arg(long)]
        big: Option<PathBuf>,
        /// Write each LUT as a 1024x32 PNG strip into this directory.
        #[arg(long)]
        png: Option<PathBuf>,
    },
    /// Copy the files of the disc image (XDVDFS) to `<out>/<path>` (the disc's own files: `default.xex`, the archives,
    /// the movies); `--list` only prints them.
    DiscExtract {
        iso: PathBuf,
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long)]
        filter: Option<String>,
        #[arg(long)]
        list: bool,
    },
    /// Content ids and content hashes for modding (https://github.com/MnkyArts/ProjectAvalanche/wiki/Mod-Tools).
    Content {
        #[command(subcommand)]
        command: ContentCommand,
    },
    /// Mod packages: make, check, pack and install them (https://github.com/MnkyArts/ProjectAvalanche/wiki/Mod-Tools).
    Mod {
        #[command(subcommand)]
        command: ModCommand,
    },
    /// Textures as the port decodes them, and a file against the uses of the texture it replaces
    /// (https://github.com/MnkyArts/ProjectAvalanche/wiki/Mod-Tools).
    Texture {
        #[command(subcommand)]
        command: texture_cli::TextureCommand,
    },
    /// A glTF file as the port reads it for one use: nodes, LODs, collision, materials, caps and findings
    /// (https://github.com/MnkyArts/ProjectAvalanche/wiki/Mod-Tools).
    Model {
        #[command(subcommand)]
        command: model_cli::ModelCommand,
    },
    /// The player's DLC packages: extract them, install a folder or `.zip` of them, list them.
    Dlc {
        #[command(subcommand)]
        command: DlcCommand,
    },
    /// The player's title updates: install a folder, `.zip` or package and list the installed ones.
    Tu {
        #[command(subcommand)]
        command: TuCommand,
    },
    /// One-time data setup straight from the disc image: every archive the viewer reads,
    /// extracted to `<out>/big/<archive>/` (as `extract` lays them out); resumable.
    Setup {
        /// The SSX (2012) Xbox 360 disc image (`.iso`), read only.
        iso: PathBuf,
        #[arg(long)]
        out: Option<PathBuf>,
        /// Only check the image and print what would be extracted.
        #[arg(long)]
        inspect: bool,
    },
    /// A data folder's state as the launcher and the game read it (its marker, its index, its files against the
    /// index's rows), and how long the check took.
    DataCheck { data: PathBuf },
}

#[derive(Subcommand)]
enum TuCommand {
    /// Install the title updates of a folder, `.zip` or package file below `<out>/Title Updates` and write `tu.toml`.
    Install {
        source: PathBuf,
        /// The DLC folder (`<app dir>/DLC`): the updates go into its `Title Updates/`.
        #[arg(long)]
        out: PathBuf,
        /// The disc's extracted archive root, whose `../disc/default.xex` is the header the delta patch decodes
        /// against (without it the version still reads, the build date does not).
        #[arg(long)]
        big: Option<PathBuf>,
        /// Replace an installed update of the same folder.
        #[arg(long)]
        replace: bool,
    },
    /// List the installed updates: the one applied, the others and why not.
    List {
        /// The DLC folder or its `Title Updates/` folder.
        root: PathBuf,
        /// The disc's extracted archive root (the retail header, for the build dates).
        #[arg(long)]
        big: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
enum DlcCommand {
    /// Extract the inner archive of validated DLC packages to `<out>/<info.dlc mount name>/data/…`, with the decode
    /// root (`bootcache/data/xenon/…`) when `--schema` names the disc's extracted root.
    Extract {
        packages: Vec<PathBuf>,
        #[arg(long)]
        out: PathBuf,
        /// The disc's extracted archive root (`big/` of a data folder): its `attribdb_schema` decodes the packages'
        /// vaults; without it the packages mount their textures and models only.
        #[arg(long)]
        schema: Option<PathBuf>,
    },
    /// Install a folder or `.zip` of the player's content packages into the DLC folder `--out` and write `dlc.toml`.
    Install {
        source: PathBuf,
        #[arg(long)]
        out: PathBuf,
        /// The disc's extracted archive root, for the packages' decode roots.
        #[arg(long)]
        schema: Option<PathBuf>,
        /// Replace an installed package of the same mount name.
        #[arg(long)]
        replace: bool,
    },
    /// List the installed packages of a DLC folder and the unlockables they name.
    List { root: PathBuf },
}

#[derive(Subcommand)]
enum ContentCommand {
    /// The base game's content ids, `id \t kind \t source` (to `--out`, else stdout; the counts on the other stream).
    Ids {
        /// Only this kind (`texture`, `model`, `sound`, …).
        #[arg(long)]
        kind: Option<String>,
        /// Only rows whose id or source contains this text.
        #[arg(long)]
        grep: Option<String>,
        /// Also how the catalogue was read: each source's summary and each kind's notes.
        #[arg(long)]
        detail: bool,
        /// The data folder `ssx-assets setup` made (`big/`, `disc/`); default: the one the launcher set up.
        #[arg(long)]
        data: Option<PathBuf>,
        #[arg(long)]
        out: Option<PathBuf>,
        /// The installed DLC packages (the folder of `dlc.toml`), mounted as the game mounts them: a DLC track whose
        /// folder only its package holds is listed while it is mounted; default: `<app dir>/DLC`, the folder the
        /// launcher passes the game.
        #[arg(long)]
        dlc: Option<PathBuf>,
    },
    /// The sim content id of a session on a track's drop: BLAKE3 over the sorted (id, field
    /// class, content hash) of every simulation input the ride reads — the disc's files by `content.tsv`, every
    /// record the enabled mods change under the policy; `--rows` lists them (id, class, hash, layer).
    SimId {
        /// The track (`alps0101`; `all`: every track).
        track: String,
        /// The drop's `ui_drop` (`exp_alps_vorassay_drop_3`; `content ids --kind drop` lists them; `all`: every
        /// ui_drop ridden on the track).
        drop: String,
        /// The data folder `ssx-assets setup` made (`big/`, `disc/`, `content.tsv`); default: the one the launcher set
        /// up.
        #[arg(long)]
        data: Option<PathBuf>,
        /// The client-mod policy: `any` (single player), `presentation` (a session's default), `none`.
        #[arg(long, default_value = "any")]
        policy: String,
        /// Without the app folder's enabled mods (the base game's id).
        #[arg(long)]
        no_mods: bool,
        /// Every input row.
        #[arg(long)]
        rows: bool,
    },
    /// Every field of a kind as the port's readers and checks take it: its type, class (simulation, presentation,
    /// view), range, allowed values and section of `content.md`, generated from the readers' own tables (a range the
    /// port does not check is null); `--list` lists the kinds.
    Schema {
        /// The kind (`tuning`, `material`, `object`, `particles`, `shader-hooks` …; `--list` lists them).
        #[arg(required_unless_present = "list")]
        kind: Option<String>,
        /// The data folder `ssx-assets setup` made (the kinds the disc defines: the data records, lighting, post-FX);
        /// default: the one the launcher set up.
        #[arg(long)]
        data: Option<PathBuf>,
        /// Lists the kinds (name, section, whether it reads the data folder, what it describes) instead.
        #[arg(long, conflicts_with = "kind")]
        list: bool,
        /// `human` (a line a field) or `json` (one document on stdout, `version` 1).
        #[arg(long, value_enum, default_value = "human")]
        format: mod_cli::FormatArg,
    },
    /// BLAKE3 of every extracted member and loose movie into `<data>/content.tsv` (path, size, hash).
    Hash {
        data: PathBuf,
        /// Hashing threads (default: the machine's, at most 8).
        #[arg(long)]
        threads: Option<usize>,
    },
    /// A part of the base game from your own disc as an open-format starting point for a mod, for your own use: a
    /// texture as PNG (DDS for normal maps, cubes and with `--blocks`), a model as `.glb`, a material as
    /// `material.toml`, an object as `.glb` + `object.toml` + `material.toml`s, a character, gear item or board as its
    /// `.glb` + `character.toml`, `gear.toml` or `board.toml`, a lighting preset as `lighting.toml`, a post-FX preset
    /// as `postfx.toml` + its colour cube as a PNG strip, a particle system or spray table as `particles.toml`, a sound
    /// of the game's effects as its players' samples (WAV) + `sounds.toml`, a licensed song or a Pathfinder track as
    /// WAV + `music.toml`, a movie as WebM (AV1 and Vorbis; needs FFmpeg), a screen's movie as its `.gfx`, the strings
    /// of an id prefix (`ssx:string/txt_main_menu`) as `strings/<lang>.toml` (a font is not exported: the library's are
    /// licensed typefaces), a tuning, scoring, camera, event, drop, peak, range or store record as `<kind>/<path>.toml`
    /// with each field's type, class and range, a clip of the riders' body as `.glb` + `anim.toml` (its keys as the
    /// disc stores them, on the riders' skeleton), a track's scene as `<name>.glb` (the terrain as the game draws it
    /// at the rider, the volumes, the start slots) + `<name>.objects.glb` (every placed object) + `<name>.toml` (its
    /// drops, events, objects, volumes and materials by id, the summary `track-objects` prints) + `material.toml`s;
    /// every output's BLAKE3 recorded in `<app dir>/exports.tsv` (mod tools refuse those files). Each kind:
    /// https://github.com/MnkyArts/ProjectAvalanche/wiki/Mod-Tools
    Export {
        /// The id (`ssx:texture/…`, `ssx:model/…`, `ssx:object/…`, `ssx:material/…`, `ssx:character/…`,
        /// `ssx:gear/…`, `ssx:board/…`, `ssx:lighting/…`, `ssx:postfx/…`, `ssx:particles/…`, `ssx:sound/…`,
        /// `ssx:music/…`, `ssx:movie/…`, `ssx:ui/…`, `ssx:string/…`, `ssx:tuning/…`, `ssx:scoring/…`, `ssx:camera/…`,
        /// `ssx:event/…`, `ssx:drop/…`, `ssx:peak/…`, `ssx:range/…`, `ssx:store/…`, `ssx:anim/…`, `ssx:track/…`;
        /// `content ids` lists them).
        id: String,
        /// The folder the files go to.
        #[arg(long, default_value = ".")]
        out: PathBuf,
        /// A plane texture's GPU blocks as they are on the disc (a DDS, every level) instead of a PNG.
        #[arg(long)]
        blocks: bool,
        /// The data folder `ssx-assets setup` made (`big/`, `disc/`); default: the one the launcher set up.
        #[arg(long)]
        data: Option<PathBuf>,
        /// The package namespace an exported object's `object.toml` names its model and materials in.
        #[arg(long, default_value = "my-mod")]
        package: String,
        /// The installed DLC packages (the folder of `dlc.toml`) a track's export reads, mounted as the game mounts
        /// them: a DLC track's folder, its objects' models and records, its events; default: `<app dir>/DLC`, the
        /// folder the launcher passes the game. The other kinds export the disc's.
        #[arg(long)]
        dlc: Option<PathBuf>,
        /// A rider dressed in these disc items (`ssx:gear/…`, `ssx:board/…`, comma-separated or repeated) as a ride
        /// dresses the player: every part it draws, `outfit.toml` and `weights.toml` (characters only).
        #[arg(long, value_delimiter = ',')]
        wear: Vec<String>,
        /// A rider's disc clips (`ssx:anim/…`, comma-separated or repeated) as glTF animations on its skeleton
        /// (characters only; at most 8, no additive clip).
        #[arg(long, value_delimiter = ',')]
        clips: Vec<String>,
    },
}

struct OpenArchive {
    map: Mmap,
    big: BigArchive,
}

fn run_dlc(command: DlcCommand) -> Result<()> {
    use ssx_assets::content::dlc;
    use ssx_formats::dlc::DlcPackage;
    match command {
        DlcCommand::Extract { packages, out, schema } => {
            if packages.is_empty() {
                anyhow::bail!("dlc extract needs at least one package");
            }
            let (mut count, mut members, mut bytes) = (0usize, 0usize, 0u64);
            for path in packages {
                let data = fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
                let package = DlcPackage::parse(&data).with_context(|| path.display().to_string())?;
                let name = package.info().name.clone();
                let target = out.join(&name);
                if target.exists() {
                    anyhow::bail!("{}: already extracted", target.display());
                }
                let mut notes = Vec::new();
                let extracted = dlc::extract_package(&package, &target, schema.as_deref(), &mut notes)
                    .map_err(anyhow::Error::msg)?;
                for note in &notes {
                    println!("  {note}");
                }
                println!(
                    "{}: {name} -> {} ({} members, {} bytes)",
                    path.display(),
                    target.display(),
                    extracted.members,
                    extracted.bytes
                );
                count += 1;
                members += extracted.members;
                bytes += extracted.bytes;
            }
            println!("{count} packages, {members} members, {bytes} bytes -> {}", out.display());
        }
        DlcCommand::Install { source, out, schema, replace } => {
            let schema = schema.or_else(default_disc_root);
            if let Some(s) = &schema {
                println!("schema {}", s.display());
            }
            match dlc::install(&source, &out, schema.as_deref(), replace) {
                Ok(report) => {
                    for line in report.lines() {
                        println!("{line}");
                    }
                    println!("installed below {}", out.display());
                }
                Err(dlc::InstallError::Exists(exists)) => {
                    anyhow::bail!("{} ({}) is installed; pass --replace to replace it", exists.display, exists.folder)
                }
                Err(e) => return Err(anyhow::anyhow!("{e}")),
            }
        }
        DlcCommand::List { root } => {
            let set = dlc::DlcSet::load(&root);
            for line in set.lines() {
                println!("{line}");
            }
            let unlocked = set.unlockables();
            println!("unlockables: {:?}", unlocked.tokens);
            for problem in &unlocked.problems {
                println!("  {problem}");
            }
            if set.packages.is_empty() {
                println!("no packages below {}", root.display());
            }
        }
    }
    Ok(())
}

fn run_tu(command: TuCommand) -> Result<()> {
    use ssx_assets::content::title_update;
    match command {
        TuCommand::Install { source, out, big, replace } => {
            let big = big.or_else(default_disc_root);
            let header = big.as_deref().and_then(title_update::retail_header);
            match title_update::install(&source, &out, header.as_deref(), replace) {
                Ok(report) => {
                    for line in report.lines() {
                        println!("{line}");
                    }
                    println!("installed below {}", title_update::root(&out).display());
                }
                Err(title_update::InstallTuError::Exists(exists)) => {
                    anyhow::bail!("{} ({}) is installed; pass --replace to replace it", exists.display, exists.folder)
                }
                Err(e) => return Err(anyhow::anyhow!("{e}")),
            }
        }
        TuCommand::List { root, big } => {
            let tu_root = if root.join(title_update::LIST_FILE).is_file() || root.ends_with(title_update::TU_DIR) {
                root
            } else {
                title_update::root(&root)
            };
            let big = big.or_else(default_disc_root);
            let header = big.as_deref().and_then(title_update::retail_header);
            let set = title_update::TuSet::load(&tu_root, header.as_deref());
            for line in set.lines() {
                println!("{line}");
            }
            match set.mounted() {
                Some(e) => println!("applied: {} (XEX {})", e.folder, e.version_text()),
                None => println!("no title update applies below {}", tu_root.display()),
            }
        }
    }
    Ok(())
}

fn data_dir(given: Option<PathBuf>) -> PathBuf {
    given.unwrap_or_else(ssx_assets::setup::launcher_data_dir)
}

// PORT(choice): the content tools mount the DLC packages the launcher passes the game (`--dlc-root <app dir>/DLC`, the
// launcher's DLC page installs them there) unless `--dlc` names another folder; a folder without packages mounts none.
// The console mounted the packages it found on its storage devices and had no content tools.
pub(crate) fn dlc_dir(given: Option<PathBuf>, app: Option<&Path>) -> Option<PathBuf> {
    given.or_else(|| app.map(|a| a.join(ssx_assets::content::dlc::DLC_DIR)))
}

fn big_dir(given: Option<PathBuf>) -> PathBuf {
    given.unwrap_or_else(|| ssx_assets::setup::big_root(&ssx_assets::setup::launcher_data_dir()))
}

fn default_disc_root() -> Option<PathBuf> {
    Some(big_dir(None)).filter(|p| p.join("cache1/data/xenon/attribdb").is_dir())
}

fn open(path: &Path) -> Result<OpenArchive> {
    let file = fs::File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let map = unsafe { Mmap::map(&file)? };
    let big = BigArchive::parse(&map).with_context(|| format!("parsing {}", path.display()))?;
    Ok(OpenArchive { map, big })
}

fn matches(entry: &BigEntry, filter: &Option<String>) -> bool {
    filter.as_ref().is_none_or(|f| entry.path().contains(f.as_str()))
}

fn main() -> std::process::ExitCode {
    ssx_core::program_build!();
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Error: {}", ssx_core::text::Chain(e.as_ref()));
            std::process::ExitCode::FAILURE
        }
    }
}

fn run() -> Result<()> {
    match Cli::parse().command {
        Command::VaultDump { vlt, schema, with, strings, collection, class, depth, json } => {
            let collections = collection;
            ssx_assets::vault::run(&ssx_assets::vault::Options {
                vlt,
                schema,
                with,
                strings,
                collections,
                class,
                depth,
                json,
            })?;
        }
        Command::List { archive, filter } => {
            let a = open(&archive)?;
            for e in a.big.entries.iter().filter(|e| matches(e, &filter)) {
                let stored = a.big.member(&a.map, e)?;
                let container = chunk::detect(&stored).map_or("-".to_string(), |k| format!("{k:?}"));
                println!("{:08x}  {:>10}  {:<4}  {}", e.hash, e.size, container, e.path());
            }
        }
        Command::Extract { archives, out, filter } => {
            for archive in archives {
                let a = open(&archive)?;
                let stem = archive.file_stem().context("archive has no file name")?;
                let root = out.join(stem);
                let (mut count, mut failed) = (0usize, 0usize);
                for e in a.big.entries.iter().filter(|e| matches(e, &filter)) {
                    let member = a.big.member(&a.map, e)?;
                    let data = match chunk::decompress_if_needed(&member) {
                        Ok(data) => data,
                        Err(err) => {
                            eprintln!("skipped {}: {}: {err}", archive.display(), e.path());
                            failed += 1;
                            continue;
                        }
                    };
                    let dest = root.join(e.path());
                    fs::create_dir_all(dest.parent().expect("member path has a parent"))?;
                    fs::write(&dest, data)?;
                    count += 1;
                }
                println!("{}: extracted {count} members to {}, {failed} skipped", archive.display(), root.display());
            }
        }
        Command::Character { name, track, big, clips } => character_report(&big_dir(big), &track, &name, clips)?,
        Command::TrackObjects { track, big, verbose, dlc } => {
            use ssx_assets::track_objects::load_track_objects;
            let big = big_dir(big);
            if let Some(root) = &dlc {
                let report = ssx_assets::content::GameContent::of(&big).mount_dlc(root);
                for line in report.lines() {
                    println!("{line}");
                }
            }
            let objs = load_track_objects(&big, &track, None)?;
            let summary = ssx_assets::content::export::track::ObjectsSummary::of(&big, &objs);
            if verbose {
                for line in ssx_assets::content::export::track::object_lines(&objs) {
                    println!("{line}");
                }
                for (idx, ps) in &objs.instances {
                    let Some(o) = objs.objects.get(*idx) else { continue };
                    let wanted = o
                        .lods
                        .iter()
                        .flatten()
                        .any(|m| m.geometry.contains("pagoda") || m.geometry.contains("rushmore"));
                    if wanted {
                        for p in ps {
                            println!("  {} at {:?}", o.name, p.position);
                        }
                    }
                }
            }
            for line in summary.lines(&track) {
                println!("{line}");
            }
        }
        Command::TrackLighting { track, big, verbose } => {
            let big = big_dir(big);
            let drops = ssx_assets::track_lighting::load_track_drops(&big, &track)?;
            println!("{track}: {} drops", drops.len());
            let mut shown = std::collections::BTreeSet::new();
            for d in &drops {
                let l = &d.lighting;
                println!(
                    "  drop {:08x} {} peak {} post-fx {} selectable {} -> {} ({} floats, {} vectors, {} textures)",
                    d.key,
                    d.text_id.as_deref().unwrap_or("-"),
                    d.peak.as_deref().unwrap_or("-"),
                    d.postfx.as_deref().unwrap_or("-"),
                    d.selectable,
                    l.name,
                    l.floats.len(),
                    l.vectors.len(),
                    l.textures.len()
                );
                if verbose && shown.insert(l.name.clone()) {
                    for (k, v) in &l.textures {
                        let exists = ssx_assets::track_objects::asset_file(&big, &format!("{v}.xpr")).is_some();
                        println!("      {k:<32} {v}{}", if exists { "" } else { "  (MISSING)" });
                    }
                    for (k, v) in &l.vectors {
                        println!("      {k:<32} {v:?}");
                    }
                    for (k, v) in &l.floats {
                        println!("      {k:<32} {v}");
                    }
                }
            }
        }
        Command::TrackMaterials { track, big } => {
            let big = big_dir(big);
            for (file, m) in ssx_assets::terrain_material::load_track_materials(&big, &track)? {
                println!("{file}: {} (effect {:?}, technique {:?})", m.name, m.effect, m.technique);
                for (param, path) in &m.textures {
                    let exists = m.texture_file(&big, param).is_some_and(|p| p.is_file());
                    println!("    {param:<24} {path}{}", if exists { "" } else { "  (MISSING)" });
                }
                let floats: Vec<String> = m.floats.iter().map(|(k, v)| format!("{k}={v}")).collect();
                println!("    {}", floats.join(" "));
                for (k, v) in &m.vectors {
                    println!("    {k} = {v:?}");
                }
            }
        }
        Command::TrackInfo { dir } => {
            let pieces = ssx_assets::terrain::load_track(&dir)?;
            let mut total = ssx_assets::terrain::TriMesh::default();
            for p in &pieces {
                let m = ssx_assets::terrain::file_trimesh(&p.subd);
                println!(
                    "{:<45} meshes {:>4} verts {:>7} tris {:>7}",
                    p.path.file_name().unwrap().to_string_lossy(),
                    p.subd.meshes.len(),
                    m.positions.len(),
                    m.triangle_count()
                );
                total.append(&m);
            }
            println!(
                "total: verts {} tris {} bounds {:?}",
                total.positions.len(),
                total.triangle_count(),
                total.bounds()
            );
            println!(
                "refined (the game's {} levels): tris {} (budget {})",
                ssx_assets::subdiv::GAME_LEVELS,
                ssx_assets::terrain::refined_triangles(&pieces),
                ssx_assets::terrain::MAX_REFINED_TRIANGLES
            );
        }
        Command::Manifest { archives, out } => {
            let mut w = std::io::BufWriter::new(fs::File::create(&out)?);
            writeln!(w, "archive\tpath\thash\tstored_size\tcontainer\tsize\tmagic")?;
            for archive in archives {
                let a = open(&archive)?;
                let name = archive.file_name().context("archive has no file name")?.to_string_lossy();
                for e in &a.big.entries {
                    let stored = a.big.member(&a.map, e)?;
                    let kind = chunk::detect(&stored);
                    let (container, size, head) = match kind {
                        Some(k) => {
                            let full = chunk::read_header(&stored)?.full_size as usize;
                            let data = chunk::decompress(&stored).ok();
                            let head = data.map(|d| d[..d.len().min(4)].to_vec());
                            (format!("{k:?}"), full, head)
                        }
                        None => ("-".into(), stored.len(), Some(stored[..stored.len().min(4)].to_vec())),
                    };
                    let magic: String = head.map_or("ERROR".into(), |h| h.iter().map(|b| format!("{b:02x}")).collect());
                    writeln!(w, "{name}\t{}\t{:08x}\t{}\t{container}\t{size}\t{magic}", e.path(), e.hash, e.size)?;
                }
            }
        }
        Command::XexDump { xex, out } => {
            let d = ssx_assets::exe::dump_xex(&xex, &out)?;
            println!(
                "{}: {} bytes at {:#010x}, entry {:#010x}",
                d.pe_name, d.image_size, d.load_address, d.entry_point
            );
            println!("  payload blocks with matching SHA-1: {}, LZX frames: {}", d.blocks, d.frames);
            println!("  page digest chain: {} pages of {:#x} bytes verified", d.pages, d.page_size);
            println!(
                "  PE: machine {:#06x}, subsystem {}, timestamp {:#010x}, entry rva {:#x}, size_of_image {:#x}",
                d.pe.machine, d.pe.subsystem, d.pe.timestamp, d.pe.entry_rva, d.pe.size_of_image
            );
            for s in &d.pe.sections {
                println!(
                    "  {:<8} {:#010x} {:>#10x} {:#010x}",
                    s.name,
                    d.load_address.wrapping_add(s.virtual_address),
                    s.virtual_size,
                    s.characteristics
                );
            }
            for (lib, n) in &d.import_counts {
                println!("  imports: {lib}: {n} records");
            }
            for (path, size) in &d.resources {
                println!("  resource {} ({size} bytes)", path.display());
            }
            for p in [&d.image_path, &d.sections_path, &d.imports_path] {
                println!("  wrote {}", p.display());
            }
        }
        Command::XprInfo { files } => {
            for path in files {
                let data = fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
                let xpr = match XprFile::parse(&data) {
                    Ok(xpr) => xpr,
                    Err(e) => {
                        println!("{}: ERROR {e}", path.display());
                        continue;
                    }
                };
                for r in &xpr.resources {
                    let f = &r.fetch;
                    let depth = if f.depth > 1 { format!("x{}", f.depth) } else { String::new() };
                    println!(
                        "{:<40} {} {:<9} {:>4}x{}{depth:<4} mips {:>2} tiled {} endian {:?} pitch {}",
                        r.name,
                        r.kind.fourcc(),
                        f.format.name(),
                        f.width,
                        f.height,
                        f.mip_max_level + 1,
                        u8::from(f.tiled),
                        f.endian,
                        f.pitch
                    );
                }
            }
        }
        Command::Setup { iso, out, inspect } => setup(&iso, out.as_deref(), inspect)?,
        Command::DataCheck { data } => {
            let start = std::time::Instant::now();
            let folder = ssx_assets::folder::check(&data);
            let seconds = start.elapsed().as_secs_f64();
            println!("{}: {} ({seconds:.3} s)", data.display(), folder.state);
            if let Some(index) = &folder.index {
                let start = std::time::Instant::now();
                let damage = ssx_assets::folder::check_files(&data, index);
                let files = start.elapsed().as_secs_f64();
                println!(
                    "  its {} files checked again: {} damaged ({files:.3} s)",
                    index.entries.len(),
                    damage.rows.len()
                );
            }
        }
        Command::Mod { command } => run_mod(command)?,
        Command::Texture { command } => texture_cli::run_texture(command)?,
        Command::Model { command } => model_cli::run_model(command)?,
        Command::Dlc { command } => run_dlc(command)?,
        Command::Tu { command } => run_tu(command)?,
        Command::Content { command } => match command {
            ContentCommand::Ids { kind, grep, detail, data, out, dlc } => {
                let dlc = dlc_dir(dlc, ssx_assets::app_folder::resolved().ok().map(|a| a.path.as_path()));
                let (kind, grep) = (kind.as_deref(), grep.as_deref());
                ssx_assets::content::run_ids(&data_dir(data), kind, grep, out.as_deref(), detail, dlc.as_deref())?
            }
            ContentCommand::Export { id, out, blocks, data, package, dlc, wear, clips } => {
                let id: ssx_content::ContentId = id.parse().map_err(|e| anyhow::anyhow!("{id}: {e}"))?;
                if !ssx_content::id::valid_namespace(&package) {
                    anyhow::bail!("--package {package:?}: a package name is lower case a-z, 0-9, `_`, `.`, `-`");
                }
                if (!wear.is_empty() || !clips.is_empty()) && id.kind() != ssx_content::Kind::Character {
                    anyhow::bail!(
                        "{id}: only a rider wears items and plays clips (--wear and --clips are for ssx:character/<name>)"
                    );
                }
                let app = ssx_assets::app_folder::checked()?.path.clone();
                let big = ssx_assets::setup::big_root(&data_dir(data));
                let files = match id.kind() {
                    ssx_content::Kind::Texture => {
                        ssx_assets::content::export::export_texture(&big, &id, &out, &app, blocks)?
                    }
                    ssx_content::Kind::Character | ssx_content::Kind::Gear | ssx_content::Kind::Board => {
                        let ids = |flag: &str, list: &[String]| {
                            list.iter()
                                .map(|w| {
                                    w.parse::<ssx_content::ContentId>()
                                        .map_err(|e| anyhow::anyhow!("--{flag} {w}: {e}"))
                                })
                                .collect::<Result<Vec<_>>>()
                        };
                        let (wear, clips) = (ids("wear", &wear)?, ids("clips", &clips)?);
                        let ask = ssx_assets::content::export_rider::RiderExport {
                            package: &package,
                            wear: &wear,
                            clips: &clips,
                        };
                        ssx_assets::content::export_rider::export(&big, &id, &out, &app, &ask)?
                    }
                    ssx_content::Kind::Anim => ssx_assets::content::anims::export::export_anim(&big, &id, &out, &app)?,
                    ssx_content::Kind::Track => {
                        let dlc = dlc_dir(dlc, Some(&app));
                        ssx_assets::content::export::track::export(&big, &id, &out, &app, dlc.as_deref())?
                    }
                    _ => ssx_assets::content::export_records::export_record(&big, &id, &out, &app, &package)?,
                };
                for f in &files {
                    println!("{}", f.display());
                }
                println!("recorded in {}", app.join(ssx_assets::content::export::EXPORTS_FILE).display());
            }
            ContentCommand::SimId { track, drop, data, policy, no_mods, rows } => {
                let Some(policy) = ssx_content::policy::ClientMods::parse(&policy) else {
                    anyhow::bail!("--policy {policy:?}: any, presentation or none");
                };
                ssx_assets::content::data::simid::run_sim_id(&data_dir(data), &track, &drop, policy, !no_mods, rows)?
            }
            ContentCommand::Schema { kind, data, list, format } => {
                use ssx_assets::content::modtool::schema;
                let json = matches!(format, mod_cli::FormatArg::Json);
                match (list, kind) {
                    (true, _) if json => println!("{}", serde_json::to_string_pretty(&schema::list_json())?),
                    (true, _) => schema::list_lines().iter().for_each(|l| println!("{l}")),
                    (false, Some(kind)) => {
                        let document = schema::document(&schema::kind(&kind)?, &data_dir(data))?;
                        if json {
                            println!("{}", serde_json::to_string_pretty(&document)?);
                        } else {
                            schema::human_lines(&document).iter().for_each(|l| println!("{l}"));
                        }
                    }
                    (false, None) => anyhow::bail!("a kind, or --list"),
                }
            }
            ContentCommand::Hash { data, threads } => {
                let default = std::thread::available_parallelism().map_or(1, |n| n.get().min(8));
                ssx_assets::content::run_hash(&data, threads.unwrap_or(default))?
            }
        },
        Command::DiscExtract { iso, out, filter, list } => disc_extract(&iso, out.as_deref(), filter.as_deref(), list)?,
        Command::Postfx { presets, big, png } => ssx_assets::postfx::run(&big_dir(big), &presets, png.as_deref())?,
        Command::XprPng { files, out, all_mips, normal_z } => {
            fs::create_dir_all(&out)?;
            let dxn = if normal_z { DxnExport::NormalZ } else { DxnExport::Raw };
            for path in files {
                let data = fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
                let xpr = XprFile::parse(&data).with_context(|| format!("parsing {}", path.display()))?;
                let stem = path.file_stem().context("file has no name")?.to_string_lossy().into_owned();
                for r in &xpr.resources {
                    let base = if xpr.resources.len() > 1 { format!("{stem}_{}", r.name) } else { stem.clone() };
                    let levels = match texture::decode_resource(&data, &xpr, r, all_mips, dxn) {
                        Ok(levels) => levels,
                        Err(e) => {
                            eprintln!("skipped {}: {e:#}", path.display());
                            continue;
                        }
                    };
                    for l in &levels {
                        let mut name = base.clone();
                        if r.kind == ResourceKind::CubeTexture {
                            name += &format!("_face{}", l.face);
                        }
                        if l.level > 0 {
                            name += &format!("_mip{}", l.level);
                        }
                        let dest = out.join(format!("{name}.png"));
                        texture::write_png(&dest, &l.image)?;
                        println!("{} ({}x{})", dest.display(), l.image.width, l.image.height);
                    }
                }
            }
        }
    }
    Ok(())
}

fn disc_extract(iso: &Path, out: Option<&Path>, filter: Option<&str>, list: bool) -> Result<()> {
    use ssx_formats::xdvdfs::Disc;
    let mut disc = Disc::open(fs::File::open(iso).with_context(|| format!("opening {}", iso.display()))?)
        .with_context(|| format!("{} is not an XDVDFS disc image", iso.display()))?;
    let files: Vec<_> = disc
        .files()
        .filter(|n| filter.is_none_or(|f| n.path.contains(f)))
        .map(|n| (n.path.clone(), n.extent()))
        .collect();
    println!("{}: {:?} layout, {} files selected", iso.display(), disc.layout, files.len());
    if list {
        for (path, e) in &files {
            println!("{:>10}  {path}", e.size);
        }
        return Ok(());
    }
    let out = out.context("--out <dir> is required (unless --list)")?;
    let start = std::time::Instant::now();
    let mut total = 0u64;
    for (path, extent) in &files {
        let dest = path.split('/').fold(out.to_path_buf(), |p, part| p.join(part));
        ssx_files::create_dir_all(dest.parent().context("file has a parent")?)?;
        ssx_files::replace_with(&dest, &ssx_files::Options::new(), |f| -> anyhow::Result<()> {
            let mut w = std::io::BufWriter::with_capacity(1 << 20, f);
            let copied = std::io::copy(&mut disc.reader(*extent)?, &mut w)?;
            w.into_inner().map_err(|e| e.into_error())?;
            if copied != extent.size as u64 {
                anyhow::bail!("{path}: copied {copied} of {} bytes", extent.size);
            }
            Ok(())
        })?;
        total += extent.size as u64;
    }
    println!(
        "wrote {} files, {total} bytes to {} in {:.1} s",
        files.len(),
        out.display(),
        start.elapsed().as_secs_f32()
    );
    Ok(())
}

fn setup(iso: &Path, out: Option<&Path>, inspect: bool) -> Result<()> {
    use ssx_assets::setup;
    let check = setup::inspect(iso)?;
    println!(
        "{}: {} bytes, {:?} layout, {} files, {} (fingerprint {}); {} archives, {} stored bytes; {} movies, {} bytes",
        iso.display(),
        check.image_size,
        check.layout,
        check.files,
        check.pe_name,
        check.fingerprint,
        check.archives.len(),
        check.archive_bytes(),
        check.movies.len(),
        check.movie_bytes()
    );
    if inspect {
        for (name, size) in &check.archives {
            println!("  {name}.big  {size}");
        }
        for (path, size) in &check.movies {
            println!("  {path}  {size}");
        }
        return Ok(());
    }
    let out = out.context("--out <dir> is required (unless --inspect)")?;
    let start = std::time::Instant::now();
    let mut last = start;
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let summary = setup::run(iso, out, &cancel, &mut |p| {
        if last.elapsed().as_secs_f32() >= 1.0 || p.files_done == p.files_total {
            last = std::time::Instant::now();
            let pct = if p.bytes_total == 0 { 100.0 } else { 100.0 * p.bytes_done as f64 / p.bytes_total as f64 };
            println!(
                "  [{}/{}] {:<14} {:>5}/{} members  {pct:5.1}%  {:.0} MB/s",
                p.archive_index + 1,
                p.archive_count,
                p.archive,
                p.files_done,
                p.files_total,
                p.bytes_done as f64 / 1e6 / start.elapsed().as_secs_f64().max(1e-3)
            );
        }
    })?;
    println!(
        "{}: {} archives extracted, {} already done; {} members written, {} kept (the image's bytes), {} replaced (other bytes), {} failed; {} movies copied, {} kept, {} replaced; default.xex {}; {} bytes written; content.tsv {} files; {:.1} s",
        setup::big_root(out).display(),
        summary.extracted.len(),
        summary.already_done.len(),
        summary.members_written,
        summary.members_kept,
        summary.members_replaced,
        summary.failures.len(),
        summary.movies_written,
        summary.movies_kept,
        summary.movies_replaced,
        match (summary.executable_written, summary.executable_kept, summary.executable_replaced) {
            (1, _, _) => "copied",
            (_, 1, _) => "kept",
            (_, _, 1) => "replaced",
            _ => "already done",
        },
        summary.bytes_written,
        summary.content_files,
        start.elapsed().as_secs_f32()
    );
    for f in &summary.failures {
        println!("  skipped (does not decode) {f}");
    }
    Ok(())
}

fn character_report(big: &Path, track: &str, name: &str, clips: bool) -> Result<()> {
    use ssx_assets::character::load_character;
    use ssx_assets::rig_anim::{RIDE_CLIPS, frame_for_roll, ground_roll_table, load_clips};
    let c = load_character(big, track, name)?;
    println!("{}", c.summary());
    println!("rig {} ({} nodes)", c.rig_file.display(), c.rig.nodes.len());
    for p in &c.parts {
        let ssx_assets::character::PartMaterial::Disc(m) = &p.material else { continue };
        println!(
            "  {:<8} {:<22} {:>5} vertices {:>5} triangles {:>2} palette joints{} bind error {:.1e} m | {} {} [{}]",
            p.slot,
            p.mesh_name,
            p.mesh.positions.len(),
            p.mesh.triangle_count(),
            p.skin.palette.len(),
            if p.face_offsets { " (FPOF)" } else { "" },
            p.bind_error,
            m.name,
            m.effect.as_deref().unwrap_or("-"),
            m.textures.keys().map(String::as_str).collect::<Vec<_>>().join(" "),
        );
        let floats: Vec<String> = m.floats.iter().map(|(k, v)| format!("{k} {v}")).collect();
        let vectors: Vec<String> = m.vectors.iter().map(|(k, v)| format!("{k} {v:?}")).collect();
        println!("           {} {}", floats.join(", "), vectors.join(", "));
    }
    println!("left out: {}", c.left_out.join(", "));
    println!("snowboard: {}", c.snowboard_mesh.as_deref().unwrap_or("-"));
    for p in &c.problems {
        println!("problem: {p}");
    }
    if clips {
        let bind = c.bind_pose();
        let t = std::time::Instant::now();
        let loaded = load_clips(big, &c.rig, &bind, &RIDE_CLIPS)?;
        println!("{} clips bound in {:.2}s", loaded.len(), t.elapsed().as_secs_f32());
        let (board, ground) = (c.rig.find("Board").context("Board")?, c.rig.find("Ground").context("Ground")?);
        for clip in &loaded {
            let roll = ground_roll_table(clip, &c.rig, &bind, board, ground);
            let monotonic = roll.windows(2).all(|w| w[1] <= w[0]) || roll.windows(2).all(|w| w[1] >= w[0]);
            println!(
                "  {:<30} {:<5} end {:>3} ({:.2} s){} {:>3} nodes driven, {:>2} channels unbound | ground roll in board \
                 space {:+.1} .. {:+.1} deg{} | roll 0 at frame {:.1}",
                clip.name,
                clip.codec,
                clip.end_frame,
                clip.duration(),
                if clip.additive { " additive" } else { "" },
                clip.driven.len(),
                clip.unbound,
                roll.first().copied().unwrap_or(0.0),
                roll.last().copied().unwrap_or(0.0),
                if monotonic { " (monotonic)" } else { "" },
                frame_for_roll(&roll, 0.0),
            );
        }
    }
    Ok(())
}

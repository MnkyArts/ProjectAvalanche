use std::path::PathBuf;

use anyhow::Result;
use clap::Subcommand;
use ssx_content::texture::TextureKind;
use ssx_modtool::content::modtool::texture::{check, decode};

use crate::mod_cli::FormatArg;

/// `--kind`'s values (`textures.toml`'s `kind`).
#[derive(Clone, Copy, Debug, clap::ValueEnum)]
pub enum KindArg {
    Color,
    Normal,
    Data,
}

impl From<KindArg> for TextureKind {
    fn from(k: KindArg) -> Self {
        match k {
            KindArg::Color => TextureKind::Color,
            KindArg::Normal => TextureKind::Normal,
            KindArg::Data => TextureKind::Data,
        }
    }
}

#[derive(Subcommand)]
pub enum TextureCommand {
    /// Decodes a texture file (with its folder's `textures.toml`) or a base-game texture id as the port does and writes
    /// one 8-bit RGBA PNG per level and face into `--out` (made new, or an empty folder): `<face>/<level>.png`, the
    /// faces `plane`, a cube's `px nx py ny pz nz`, a volume's `slice00` …. Nothing is written for a refused file.
    Decode {
        /// A `.png`, `.jpg`, `.jpeg`, `.ktx2` or `.dds` file, or a texture id (`ssx:texture/…`; a file whose name reads
        /// as an id is given as `./<name>`).
        source: String,
        #[arg(long)]
        out: PathBuf,
        /// The data folder `ssx-assets setup` made; default: the one the launcher set up.
        #[arg(long)]
        data: Option<PathBuf>,
        /// The kind the texels are read as, in place of the folder's `textures.toml` (an id: the disc's decode then
        /// this kind's channel layout).
        #[arg(long, value_enum)]
        kind: Option<KindArg>,
        /// `human` (a line a picture) or `json` (one `ssx-texture-decode/1` document on stdout).
        #[arg(long, value_enum, default_value = "human")]
        format: FormatArg,
    },
    /// Checks a texture file against every use the port has for the base-game texture `--as` names: per use whether the
    /// loader takes it (or its sentence why not) and the GPU format a load uploads; the disc's texture beside it.
    Check {
        file: PathBuf,
        #[arg(long = "as", value_name = "ID")]
        as_id: String,
        #[arg(long)]
        data: Option<PathBuf>,
        /// `human` (a line a finding) or `json` (one `ssx-texture-check/1` document on stdout).
        #[arg(long, value_enum, default_value = "human")]
        format: FormatArg,
    },
}

fn big_root(data: Option<PathBuf>) -> PathBuf {
    ssx_assets::setup::big_root(&data.unwrap_or_else(ssx_assets::setup::launcher_data_dir))
}

fn text(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Null => "-".into(),
        other => other.to_string(),
    }
}

fn print_messages(list: &serde_json::Value, key: &str, prefix: &str) {
    for e in list.as_array().into_iter().flatten() {
        println!("{prefix}{}", text(&e[key]));
    }
}

pub fn run_texture(command: TextureCommand) -> Result<()> {
    match command {
        TextureCommand::Decode { source, out, data, kind, format } => {
            let src = decode::Source::parse(&source);
            let (document, refused) = decode::run(&src, &out, &big_root(data), kind.map(Into::into));
            match format {
                FormatArg::Json => println!("{}", serde_json::to_string_pretty(&document)?),
                FormatArg::Human => {
                    print_messages(&document["errors"], "message", "error: ");
                    for l in document["levels"].as_array().into_iter().flatten() {
                        println!(
                            "{}: {} level {} {}×{} ({})",
                            text(&l["png"]),
                            text(&l["face"]),
                            l["level"],
                            l["width"],
                            l["height"],
                            text(&l["origin"])
                        );
                    }
                    if !refused {
                        println!(
                            "{} {}, kind {} ({}), stored as {}",
                            text(&document["shape"]),
                            text(&document["source"]["format"]),
                            text(&document["kind"]),
                            text(&document["kind_source"]),
                            text(&document["gpu_format"])
                        );
                    }
                }
            }
            if refused {
                anyhow::bail!("{}: refused", ssx_core::text::shown_max(&source, ssx_core::text::PATH_CHARS));
            }
        }
        TextureCommand::Check { file, as_id, data, format } => {
            let (document, failed) = check::run(&file, &as_id, &big_root(data));
            match format {
                FormatArg::Json => println!("{}", serde_json::to_string_pretty(&document)?),
                FormatArg::Human => {
                    for f in document["findings"].as_array().into_iter().flatten() {
                        println!("{}: {}", text(&f["severity"]), text(&f["message"]));
                    }
                    for line in document["coverage"].as_array().into_iter().flatten() {
                        println!("coverage: {}", text(line));
                    }
                    let c = &document["counts"];
                    println!("{} errors, {} warnings, {} notes", c["error"], c["warning"], c["note"]);
                }
            }
            if failed {
                let c = &document["counts"];
                anyhow::bail!(
                    "{}: {} errors",
                    ssx_core::text::shown_max(&file.to_string_lossy(), ssx_core::text::PATH_CHARS),
                    c["error"]
                );
            }
        }
    }
    Ok(())
}

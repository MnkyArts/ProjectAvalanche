use std::path::PathBuf;

use anyhow::Result;
use clap::Subcommand;
use ssx_modtool::content::modtool::model_info::{self, Request, Use};

use crate::mod_cli::FormatArg;

#[derive(Subcommand)]
pub enum ModelCommand {
    /// A `.glb` / `.gltf` file read by the port's own reader for one use, in the package it sits in (the nearest folder
    /// above it with a `resource.toml`, else its folder): every node with its path, kind, LOD, collision and world
    /// transform, every primitive with its counts, the LODs, the collision and its clusters, the materials, the caps
    /// against what was measured, and the findings `mod check` gives the file for that use; exits 1 on an error.
    Info {
        file: PathBuf,
        /// What the port reads the file as: `static` (a model entry), `object` (with the package's `object.toml`s
        /// that name it), `character`, `gear`, `board` (skinned, bound to the riders' skeleton), `map` (with the
        /// package's `map.toml`s that name it as their scene).
        #[arg(long = "use", value_name = "USE", default_value = "static", value_parser = Use::parse)]
        use_: Use,
        /// The data folder `ssx-assets setup` made (the riders' skeleton for a rider use); default: the one the launcher
        /// set up.
        #[arg(long)]
        data: Option<PathBuf>,
        /// A character's or gear item's face set: the disc character whose face offsets its skins bind to (its
        /// `character.toml`'s `face`, a gear item's `rider`); default: the plain rig.
        #[arg(long)]
        face: Option<String>,
        /// A gear item's `GearItemType` (its `gear.toml`'s `slot`: wingsuit, iceaxe, armour, thermal, oxygen,
        /// headlamp, pulsegoggles, jacket, pants); required with `--use gear`.
        #[arg(long)]
        gear_type: Option<String>,
        /// `human` (a line a finding, then the LODs and the caps) or `json` (one document on stdout, `version` 1).
        #[arg(long, value_enum, default_value = "human")]
        format: FormatArg,
    },
}

fn text(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Null => "-".into(),
        other => other.to_string(),
    }
}

pub fn run_model(command: ModelCommand) -> Result<()> {
    match command {
        ModelCommand::Info { file, use_, data, face, gear_type, format } => {
            let data = data.unwrap_or_else(ssx_assets::setup::launcher_data_dir);
            let big_root = ssx_assets::setup::big_root(&data);
            let req = Request { file: file.clone(), use_, big_root, face, gear_type };
            let (document, failed) = model_info::run(&req);
            match format {
                FormatArg::Json => println!("{}", serde_json::to_string_pretty(&document)?),
                FormatArg::Human => {
                    for f in document["findings"].as_array().into_iter().flatten() {
                        let at = match f["line"].as_u64() {
                            Some(l) if l > 0 => format!("{}:{l}:{}", text(&f["file"]), f["column"]),
                            _ => text(&f["file"]),
                        };
                        println!("{at}: {}: {}", text(&f["severity"]), text(&f["message"]));
                    }
                    for l in document["lod"].as_array().into_iter().flatten() {
                        println!(
                            "LOD {}: {} parts, {} vertices, {} triangles ({})",
                            l["level"],
                            l["parts"],
                            l["vertices"],
                            l["triangles"],
                            l["nodes"].as_array().into_iter().flatten().map(text).collect::<Vec<_>>().join(", ")
                        );
                    }
                    for (name, c) in document["caps"].as_object().into_iter().flatten() {
                        println!("cap {name}: {} of {} ({})", text(&c["value"]), c["limit"], text(&c["ok"]));
                    }
                    let c = &document["counts"];
                    println!("{} errors, {} warnings, {} notes", c["error"], c["warning"], c["note"]);
                }
            }
            if failed {
                anyhow::bail!(
                    "{}: {} errors",
                    ssx_core::text::shown_max(&file.to_string_lossy(), ssx_core::text::PATH_CHARS),
                    document["counts"]["error"]
                );
            }
        }
    }
    Ok(())
}

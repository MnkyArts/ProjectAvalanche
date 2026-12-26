use std::path::Path;

use anyhow::Result;

pub const SCRIPT_ID: &str = "ssx:script/scripts/default_global_objectives";
const SCRIPT_FILE: &str = "scripts/default_global_objectives.lua";

fn manifest(name: &str) -> String {
    format!(
        r#"# The manifest of the package "{name}" (Project Avalanche). Every key: https://github.com/MnkyArts/ProjectAvalanche/wiki/Resource-Packages
# Overriding the game's own scripts: https://github.com/MnkyArts/ProjectAvalanche/wiki/Overriding-Game-Scripts
# Check it with `ssx-assets mod check <folder>`, pack it with `ssx-assets mod pack <folder>`.

[resource]
name = "{name}"
version = "0.1.0"
title = "{name}"
authors = []
description = "An objective of its own in every level: the rider falls once, 50 metres down the course"
api = 1
type = "mod"
priority = 0

# The game's own Lua scripts replaced by id: `ssx-assets content ids --kind script` lists them, `ssx-assets content
# export <id>` writes one from your own disc as a starting point (the exported file itself may not be shipped). Your
# file replaces the whole script.
[override]
"{SCRIPT_ID}" = "{SCRIPT_FILE}"
"#
    )
}

const SCRIPT: &str = r#"-- Replaces the game's scripts/default_global_objectives.lua, which every level runs at its start with the game's
-- other objective scripts. The game's own file holds only comments, so no objective of the game's is lost.
--
-- An objective is a list of steps run in order: a WAIT_ step waits until something is so, a DO_ step does something.
-- This one waits until the rider is 50 metres down the course (the game's own scripts wait so for their descent
-- objectives), then sets the game-state flag a death plane sets: the rider falls once, as off the edge of the course,
-- and the level goes on as after any such fall. (Set before the ride has started, the flag would be dropped.)
BeginObjective("TemplateFallAtFifty")
	WAIT_GameStateValue("Player1", FLT_Descent, GreaterThan, 50)
	DO_SetGameStateValue("Player1", BLN_TriggerDeathByDeathPlane, true)
EndObjective()
"#;

const README: &str = r#"# A game-script package

`scripts/default_global_objectives.lua` replaces the game's script of that name
(`ssx:script/scripts/default_global_objectives`; https://github.com/MnkyArts/ProjectAvalanche/wiki/Overriding-Game-Scripts).
The game runs it at the start of every level with its other objective scripts; this one adds an objective that makes
the rider fall once, 50 metres down the course.

- `ssx-assets content ids --kind script` lists the game's scripts: the objectives of the events and drops
  (`scripts/eventtype_*`, `scripts/<track>/…`), the controllers of the objects on the slopes (`scripts/…_script`),
  the badges (`scripts/init_badges`). The front end's scripts (`fe/…`) are not overridable.
- `ssx-assets content export <id> --out <folder>` writes the game's script from your own disc as a starting point.
  Change it; the exported file itself may not be shipped (`mod check` and `mod pack` refuse it).
- The scripts are Lua 5.1 and run in the game's own sandbox: each run of a script from the game has a budget of work,
  memory and source size. A script that breaks one is refused (the game's own script runs in its place, from the
  start of that batch, so nothing the refused script did is kept), the log names the package, the script and the
  limit, and the package's other script overrides are off from the next level on.
- `ssx-assets mod check <folder>` compiles each script and runs it once alone under the same limits.

The scripts decide the objectives, so they change the simulation: in single player they apply and a result ridden
with them carries the session's sim content id; a server whose policy is `client_mods = "presentation"` switches them
off for its sessions.

With `--mod-dev <folder>` the game reads a changed script at the next level start.
"#;

pub(super) fn game_script(root: &Path, name: &str) -> Result<()> {
    std::fs::write(root.join(ssx_content::manifest::MANIFEST_FILE), manifest(name))?;
    std::fs::create_dir_all(root.join("scripts"))?;
    std::fs::write(root.join(SCRIPT_FILE), SCRIPT)?;
    std::fs::write(root.join("README.md"), README)?;
    Ok(())
}

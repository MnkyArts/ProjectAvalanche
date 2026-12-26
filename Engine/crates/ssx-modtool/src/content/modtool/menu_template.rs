use std::path::Path;

use anyhow::Result;

const CLIENT_DEFS: &str = include_str!("../../../../ssx-script/defs/ssx-api2-client.d.luau");
const WIKI: &str = "https://github.com/MnkyArts/ProjectAvalanche/wiki/";

fn manifest(name: &str) -> String {
    format!(
        r#"# The manifest of the package "{name}" (Project Avalanche). Every key: {WIKI}Resource-Packages
# Its menu: {WIKI}Native-Menus; its settings: {WIKI}Settings-Pages; its actions: {WIKI}Actions
# Check it with `ssx-assets mod check <folder>`, pack it with `ssx-assets mod pack <folder>`.

[resource]
name = "{name}"
version = "0.1.0"
title = "{name}"
authors = []
description = "A menu page of its own and the speed over the ride"
# The game's API level the scripts need: level 2 has the menus, settings pages, music, model views and more (the
# definitions in types/ are this level's).
api = 2
type = "mod"
priority = 0

# Client scripts run in single player, and on a server only where its client_scripts policy allows them.
[scripts]
client = ["client/init.luau"]

# The player's settings of the package: `get("show_speed")` reads one, `onClientSettingChange` tells a change. The
# Mods page shows [settings.ui] (and the menu's first page a Settings row).
[settings]
show_speed = true
size = 28

[settings.ui]
show_speed = {{ label = "Show the speed", kind = "toggle" }}
size = {{ label = "Text size", kind = "slider", min = 16, max = 64, step = 4 }}

# The package's own controls in a ride: the player binds each to a key and a pad button on its Controls page (the
# menu's first page gets a Controls row); `onClientAction` hears them. A suggested key is one the game never reads.
[actions.reset_top]
title = "Reset the top speed"
description = "Starts this ride's top speed again."
key = "num_0"

# More than menus needs a declaration the player is told of (files they give it, the career, the rules, the textures'
# pixels): {WIKI}Mod-Permissions. After declaring one, `ssx-assets mod defs <folder>` writes the definitions with what
# it opens.
# [permissions]
"#
    )
}

fn init_luau(name: &str) -> String {
    format!(
        r#"--!strict
-- A menu page of the package's own (Options -> Mods lists it; the player can give it a key there), its settings on
-- the Mods page, and the local rider's speed drawn over the ride. The API: types/ssx-api2-client.d.luau (luau-lsp),
-- {WIKI}Client-API-Libraries and {WIKI}Native-Menus.

-- The menu's rows are tables of different kinds: one list type for the strict checker.
type Row = {{ [string]: any }}

local shown = get("show_speed") :: boolean
local size = get("size") :: number
local top = 0 -- the ride's top speed, m/s

local function kmh(speed: number): string
    return string.format("%d km/h", math.floor(speed * 3.6 + 0.5))
end

-- The Mods page's settings change while the game runs.
addEventHandler("onClientSettingChange", root, function(name, value)
    if name == "show_speed" then
        shown = value :: boolean
    elseif name == "size" then
        size = value :: number
    end
end)

-- The package's action (resource.toml's [actions]): bound by the player on the Controls page, heard in a ride.
addEventHandler("onClientAction", root, function(action, down)
    if action == "reset_top" and down then
        top = 0
    end
end)

-- A new ride starts with a new top speed.
addEventHandler("onClientStateChange", root, function(state, old)
    if state == "loading" then
        top = 0
    end
end)

addEventHandler("onClientRender", root, function()
    local rider = getLocalRider()
    if not rider then
        return
    end
    local state = getRiderState(rider)
    if not state or not state.speed then
        return
    end
    top = math.max(top, state.speed)
    if shown then
        draw.text(kmh(state.speed), 1250, 690 - size, tocolor(255, 255, 255), {{ size = size, align = "right", shadow = true }})
    end
end)

ui.menu({{
    title = "{name}",
    description = "The speed over the ride, and this ride's top speed.",
    pages = {{
        {{
            id = "main",
            title = "SPEED",
            subtitle = "A page of the package's own",
            rows = {{
                {{
                    id = "top",
                    kind = "label",
                    label = "Top speed this ride",
                    get = function()
                        return kmh(top)
                    end,
                }},
                {{
                    id = "credits",
                    kind = "label",
                    label = "Your credits",
                    get = function()
                        local profile = career.getProfile()
                        return if profile then tostring(profile.credits) else "-"
                    end,
                }},
                {{
                    id = "reset",
                    kind = "action",
                    label = "Reset the top speed",
                    run = function()
                        top = 0
                        ui.refresh()
                    end,
                }},
            }} :: {{ Row }},
        }},
    }},
}})

print("{name}: running")
"#
    )
}

fn readme(name: &str) -> String {
    format!(
        r#"{name}
{under}

A client script for Project Avalanche at API level 2.

- client/init.luau: a menu page of the package's own (ui.menu: Options -> Mods lists it, A opens it, Y gives it a
  key), the settings read with get() and followed with onClientSettingChange, the action reset_top heard with
  onClientAction (the player binds it on the menu's Controls page; it suggests Num 0), the speed drawn over the ride.
- types/ssx-api2-client.d.luau: the level-2 client API's type definitions for your editor.

Type checking is your editor's: the game compiles the scripts (syntax) but does not type-check them. With luau-lsp:

    luau-lsp analyze --platform=standard --definitions=@ssx=types/ssx-api2-client.d.luau client/init.luau

The definitions are a package's that declares nothing. A function that needs a declaration ([permissions]: files,
career, rules, textures) is absent from them, as from the package's scripts; after declaring one,
`ssx-assets mod defs <folder>` writes the definitions with the functions it opens.

The game finds a module from the package's root (`require("lib/x")` is lib/x.luau wherever the requiring script is);
luau-lsp from the requiring file's folder, except for a file named init.luau, whose folder's parent it starts from:
keep a script that requires modules at client/init.luau and both find the same file.

Check the package with `ssx-assets mod check <folder>`, pack it with `ssx-assets mod pack <folder>`, install it from
the launcher's Mods page. While you write it, `avalanche-game --mod-dev <folder>` restarts the scripts when a file
changes; F9 shows the script monitor. Every page: {WIKI}Home
"#,
        under = "=".repeat(name.len())
    )
}

pub fn menu(root: &Path, name: &str) -> Result<()> {
    std::fs::write(root.join(ssx_content::manifest::MANIFEST_FILE), manifest(name))?;
    for dir in ["client", "types"] {
        std::fs::create_dir(root.join(dir))?;
    }
    std::fs::write(root.join("client/init.luau"), init_luau(name))?;
    std::fs::write(root.join("types/ssx-api2-client.d.luau"), CLIENT_DEFS)?;
    std::fs::write(root.join("README.md"), readme(name))?;
    Ok(())
}

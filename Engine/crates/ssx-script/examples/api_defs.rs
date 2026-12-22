//! Writes the committed Luau definitions (`defs/ssx-api<level>-<side>.d.luau`) from the API registry, as the test
//! `the_committed_definitions_are_the_generated_ones` asks after a change to the API.

use ssx_script::api::{API_LEVEL, defs};
use ssx_script::host::Side;

fn main() -> std::io::Result<()> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("defs");
    for api in 1..=API_LEVEL {
        for side in [Side::Server, Side::Client] {
            let path = dir.join(defs::file_name(side, api));
            std::fs::write(&path, defs::generate(side, api))?;
            println!("wrote {}", path.display());
        }
        if api >= 2 {
            let path = dir.join(defs::view_file_name(api));
            std::fs::write(&path, defs::generate_view(api))?;
            println!("wrote {}", path.display());
        }
    }
    Ok(())
}

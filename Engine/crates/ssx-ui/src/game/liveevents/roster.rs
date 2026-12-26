use ssx_assets::career::random::GameRandom;

use super::cache::Entry;

pub const RACERS: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RacerRow {
    pub game_object: u32,
    pub unk_04: u32,
    pub unk_08: u32,
    pub character: u32,
}

pub fn roster(
    record: &mut Entry,
    characters: &[u32],
    game_object: impl Fn(u32) -> u32,
    rng: &mut dyn GameRandom,
) -> Vec<RacerRow> {
    let mut list = characters.to_vec();
    let mut keys = [0u32; RACERS];
    let mut picks = 0;
    for key in keys.iter_mut() {
        let mut best: Option<(u32, i32)> = None;
        for (&k, &n) in &record.character_counts {
            let n = n.cast_signed();
            if n > best.map_or(-1, |(_, b)| b) {
                best = Some((k, n));
            }
        }
        let Some((k, _)) = best else { continue };
        picks += 1;
        *key = k;
        record.character_counts.remove(&k);
        if let Some(at) = list.iter().position(|&c| c == k) {
            list.remove(at);
        }
    }
    for key in keys.iter_mut().skip(picks) {
        // PORT(choice): with no character left to draw (a package's class of fewer riders than the picks leave) the
        // racer stays 0 and nothing is drawn; the console indexed its empty list past its end (the disc's class has
        // twelve riders, so three draws always find one).
        if list.is_empty() {
            break;
        }
        let len = u32::try_from(list.len()).unwrap_or(u32::MAX);
        let at = rng.below(len) as usize;
        *key = list.remove(at);
    }
    let base =
        RacerRow { game_object: ssx_formats::attrib::fnv1(b"ghost_gameobject"), unk_04: 0, unk_08: 0, character: 0 };
    let mut rows = vec![base];
    rows.extend(keys.iter().map(|&c| RacerRow { game_object: game_object(c), unk_04: 1, unk_08: 0, character: c }));
    rows
}

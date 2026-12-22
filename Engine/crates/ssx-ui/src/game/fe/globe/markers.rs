//! A port addition: the globe's markers (`mcBillboardContainer.holder_0.globe_data_<n>`, one an entry of
//! `dp_globe_data`) drawn where the globe is in the frame being drawn. The menus place them as the globe data is
//! published, in the 30 Hz FE update, while the globe's scene moves every drawn frame: on a faster screen they stepped
//! behind the turning globe. Each frame the renderer moves a marker by how far its entry has moved since the data the
//! menus placed it from (the same entry, by its key and place in the list; none moved when they differ).

use std::sync::Mutex;

use super::scene::GlobeEntry;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Marker {
    key: u32,
    kind: i32,
    x: f32,
    y: f32,
}

struct Markers {
    /// The entries as the globe data last gave them to the menus (their places as the menus have them: whole pixels).
    published: Vec<Marker>,
    /// The entries as the globe is now (this drawn frame).
    now: Vec<Marker>,
}

static MARKERS: Mutex<Markers> = Mutex::new(Markers { published: Vec::new(), now: Vec::new() });

fn marker(e: &GlobeEntry, whole: bool) -> Marker {
    let at = |v: f32| if whole { (v as i32) as f32 } else { v };
    Marker { key: e.key, kind: e.kind, x: at(e.x), y: at(e.y) }
}

/// The globe data built for the menus: the markers' places as they set them.
pub(super) fn published(entries: &[GlobeEntry]) {
    if let Ok(mut m) = MARKERS.lock() {
        m.published = entries.iter().map(|e| marker(e, true)).collect();
    }
}

/// The globe as drawn this frame: taken with the globe's frame (the drawn globe's scene, not the one the menus'
/// update after it moves on to, a frame ahead).
pub fn now(entries: &[GlobeEntry]) {
    if let Ok(mut m) = MARKERS.lock() {
        m.now = entries.iter().map(|e| marker(e, false)).collect();
    }
}

/// How far (in the stage's pixels) the marker of the globe data's entry `index` has moved since the menus placed it,
/// if it's the same entry in both.
pub fn moved(index: usize) -> Option<(f32, f32)> {
    let m = MARKERS.lock().ok()?;
    let (p, n) = (m.published.get(index)?, m.now.get(index)?);
    (p.key == n.key && p.kind == n.kind && m.published.len() == m.now.len()).then_some((n.x - p.x, n.y - p.y))
}

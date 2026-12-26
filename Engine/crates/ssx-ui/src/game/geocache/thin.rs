use ssx_physics::Vec3;
use ssx_physics::session::geotags::{GeotagRecord, Thinned};
use ssx_physics::session::tombstones::TombstoneRecord;
use ssx_ridernet_proto::EntityId;
use ssx_ridernet_proto::geocache::{GeoCacheData, GeoCacheType};

use super::value::Config;

#[derive(Clone, Debug, PartialEq)]
pub enum DropRecord {
    Online(GeoCacheData),
    Disc(GeotagRecord),
}

impl DropRecord {
    pub fn kind(&self) -> u32 {
        match self {
            DropRecord::Online(r) => r.group.kind as u32,
            DropRecord::Disc(_) => 3,
        }
    }

    pub fn online(&self) -> Option<&GeoCacheData> {
        match self {
            DropRecord::Online(r) => Some(r),
            DropRecord::Disc(_) => None,
        }
    }
}

impl Thinned for DropRecord {
    fn key(&self) -> u64 {
        match self {
            DropRecord::Online(r) => r.id.get(),
            DropRecord::Disc(d) => d.key,
        }
    }

    fn spacing_point(&self) -> Vec3 {
        match self {
            DropRecord::Online(r) => r.group.flags.first().map_or(Vec3::ZERO, |f| Vec3::new(f.x, f.y, f.z)),
            DropRecord::Disc(d) => Vec3::from_array(d.row.position),
        }
    }
}

pub trait Ranked {
    fn kind(&self) -> u32;
    fn owner(&self) -> u64;
    fn age_s(&self) -> i64;
    fn displayed(&self) -> u32;
}

impl Ranked for DropRecord {
    fn kind(&self) -> u32 {
        DropRecord::kind(self)
    }

    fn owner(&self) -> u64 {
        self.online().map_or(0, |r| r.owner.get())
    }

    fn age_s(&self) -> i64 {
        self.online().map_or(0, |r| r.age_s)
    }

    fn displayed(&self) -> u32 {
        self.online().map_or(0, |r| r.displayed)
    }
}

impl Ranked for TombstoneRecord {
    fn kind(&self) -> u32 {
        self.kind
    }

    fn owner(&self) -> u64 {
        self.owner
    }

    fn age_s(&self) -> i64 {
        self.age_s
    }

    fn displayed(&self) -> u32 {
        self.displayed
    }
}

fn online_kind(kind: u32) -> Option<GeoCacheType> {
    match kind {
        0 => Some(GeoCacheType::Normal),
        1 => Some(GeoCacheType::Sponsored),
        2 => Some(GeoCacheType::Tombstone),
        _ => None,
    }
}

pub fn first_wins<T: Ranked>(a: &T, b: &T, own: Option<EntityId>, config: Option<&Config>) -> bool {
    let own_tombstone = |r: &T| r.kind() == 2 && own.is_some_and(|o| r.owner() == o.get());
    if own_tombstone(a) {
        return true;
    }
    if own_tombstone(b) {
        return false;
    }
    let (ka, kb) = (a.kind(), b.kind());
    if (ka >= 3) != (kb >= 3) {
        return ka < 3;
    }
    if (ka == 1) != (kb == 1) {
        return ka == 1;
    }
    let Some(kind) = online_kind(ka) else {
        return true;
    };
    let window = u64::from(config.map_or(0, |c| c.raw.constants.priority_window_ms));
    let gems = config.map_or(0, |c| c.lifetime_ms(kind));
    let (age_a, age_b) = (a.age_s().wrapping_mul(1000), b.age_s().wrapping_mul(1000));
    let ending = |age: i64| gems.wrapping_sub(age as u64) < window;
    if age_a > age_b && ending(age_a) {
        return true;
    }
    if age_a < age_b && ending(age_b) {
        return false;
    }
    let (shown_a, shown_b, window) = (a.displayed(), b.displayed(), window as u32);
    if shown_a < shown_b && shown_a < window {
        return true;
    }
    if shown_a > shown_b && shown_b < window {
        return false;
    }
    age_a > age_b
}

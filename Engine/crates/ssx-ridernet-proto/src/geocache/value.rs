use super::{GeoCacheConfig, GeoCacheData, GeoCacheGroup, GeoCacheType, Quality};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Placement,
    Owner,
    Finder,
}

pub const HOURS_MAX: f32 = 24.0;
pub const ONE: f32 = 1.0;
const PER_HOUR: f32 = 0.000_277_777_8;
const MS_PER_HOUR: u64 = 3_600_000;

impl GeoCacheConfig {
    pub fn sponsor_reward(&self, id: u32) -> Option<f32> {
        self.sponsors.iter().find(|s| s.id == id).map(|s| s.reward)
    }

    pub fn lifetime_ms(&self, kind: GeoCacheType) -> u64 {
        self.types.get(kind as usize).map_or(0, |t| t.lifetime_ms)
    }

    pub fn expiry_hours(&self, kind: GeoCacheType) -> f32 {
        ((self.lifetime_ms(kind) / MS_PER_HOUR) as f32).clamp(ONE, HOURS_MAX)
    }

    pub fn value(&self, mode: Mode, record: &GeoCacheData, rider_level: usize) -> Option<u32> {
        let g = &record.group;
        let mut outer = match g.kind {
            GeoCacheType::Normal => g.option_1 as usize,
            GeoCacheType::Sponsored => g.option_2 as usize,
            GeoCacheType::Tombstone => 0,
        };
        if mode == Mode::Finder {
            outer = rider_level;
        }
        let reward = match g.kind {
            GeoCacheType::Sponsored => self.sponsor_reward(g.option_1)?,
            _ => ONE,
        };
        let inner = if g.kind == GeoCacheType::Normal { g.option_2 as usize } else { 0 };
        let q = self.reward_levels.get(outer)?.qualities.get(inner)?;
        let base = match mode {
            Mode::Placement => q.placement_bonus,
            Mode::Finder => finder_base(q),
            Mode::Owner => {
                let hours = match record.collected_at {
                    Some(at) => ceil((at.saturating_sub(record.created_at)) as f32 * PER_HOUR).clamp(ONE, HOURS_MAX),
                    None => self.expiry_hours(g.kind),
                };
                owner_base(q, hours, record.collected_at.is_none())
            }
        };
        Some(scaled(base, reward))
    }

    pub fn projected(&self, g: &GeoCacheGroup) -> Option<u32> {
        let (outer, inner) = match g.kind {
            GeoCacheType::Normal => (g.option_1 as usize, g.option_2 as usize),
            GeoCacheType::Sponsored => (g.option_2 as usize, 0),
            GeoCacheType::Tombstone => (0, 0),
        };
        let q = self.reward_levels.get(outer)?.qualities.get(inner)?;
        Some(self.projected_of(q))
    }

    pub fn projected_of(&self, q: &Quality) -> u32 {
        let hours = (self.lifetime_ms(GeoCacheType::Normal) / MS_PER_HOUR) as f32;
        trunc(hours * q.owner_per_hour as f32).wrapping_add(q.expiry_bonus)
    }
}

pub fn finder_base(q: &Quality) -> u32 {
    trunc(q.finder_per_hour as f32 * HOURS_MAX)
}

pub fn owner_base(q: &Quality, hours: f32, uncollected: bool) -> u32 {
    let earned = trunc(q.owner_per_hour as f32 * hours);
    if uncollected { earned.wrapping_add(q.expiry_bonus) } else { earned }
}

pub fn scaled(base: u32, reward: f32) -> u32 {
    trunc(base as f32 * reward)
}

fn trunc(v: f32) -> u32 {
    v as i64 as u32
}

fn ceil(v: f32) -> f32 {
    f64::from(v).ceil() as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geocache::{Constants, GeoCacheId, RewardLevel, Sponsor, TypeData};
    use crate::{AccountName, EntityId};

    fn config() -> GeoCacheConfig {
        let quality = |b: u32| Quality {
            placement_bonus: 500 * b,
            price: 2_500 * b,
            finder_per_hour: 100 * b,
            owner_per_hour: 100 * b,
            expiry_bonus: 1_000 * b,
        };
        GeoCacheConfig {
            constants: Constants {
                max_flags: 20,
                max_drop_tags: 20,
                max_shown_tags: 25,
                spacing_m: 100,
                priority_window_ms: 3_600_000,
                min_rider_level: 3,
            },
            types: [86_400_000, 86_400_000, 259_200_000].map(|lifetime_ms| TypeData { lifetime_ms }).to_vec(),
            sponsors: vec![Sponsor {
                id: 7,
                banner: "b".into(),
                banner_width: 1,
                banner_height: 1,
                lifetime_ms: 3_600_000,
                reward: 1.5,
            }],
            reward_levels: (1..=2)
                .map(|l| RewardLevel { qualities: (1..=2).map(|r| quality(l * r)).collect() })
                .collect(),
        }
    }

    fn record(kind: GeoCacheType, option_1: u32, option_2: u32, collected_after: Option<i64>) -> GeoCacheData {
        GeoCacheData {
            id: GeoCacheId::new(1).expect("an id"),
            owner: EntityId::new(2).expect("an id"),
            owner_name: AccountName::try_from("owner".to_owned()).expect("a name"),
            collector: None,
            collector_name: None,
            group: GeoCacheGroup {
                kind,
                track_key: 1,
                drop_id: 1,
                option_1,
                option_2,
                flags: Vec::new(),
                equipment: None,
            },
            displayed: 0,
            created_at: 1_000,
            collected_at: collected_after.map(|s| 1_000 + s),
            age_s: 0,
        }
    }

    #[test]
    fn the_owner_earns_per_hour_alive_or_the_lifetime_and_the_bonus_when_it_expired() {
        let c = config();
        assert_eq!(c.value(Mode::Owner, &record(GeoCacheType::Normal, 1, 1, Some(5_400)), 0), Some(800));
        assert_eq!(c.value(Mode::Owner, &record(GeoCacheType::Normal, 1, 1, Some(1)), 0), Some(400));
        assert_eq!(c.value(Mode::Owner, &record(GeoCacheType::Normal, 1, 1, Some(259_200)), 0), Some(9_600));
        assert_eq!(c.value(Mode::Owner, &record(GeoCacheType::Normal, 1, 1, None), 0), Some(9_600 + 4_000));
        let sponsored = record(GeoCacheType::Sponsored, 7, 1, None);
        assert_eq!(c.value(Mode::Owner, &sponsored, 0), Some(((200 * 24 + 2_000) as f32 * 1.5) as u32));
    }

    #[test]
    fn the_placement_the_finder_and_the_projection() {
        let c = config();
        let r = record(GeoCacheType::Normal, 0, 1, None);
        assert_eq!(c.value(Mode::Placement, &r, 0), Some(1_000));
        assert_eq!(c.value(Mode::Finder, &r, 1), Some(400 * 24));
        assert_eq!(c.projected(&r.group), Some(200 * 24 + 2_000));
    }

    #[test]
    fn indices_outside_the_table_and_unknown_sponsors_have_no_value() {
        let c = config();
        assert_eq!(c.value(Mode::Owner, &record(GeoCacheType::Normal, 2, 0, None), 0), None);
        assert_eq!(c.value(Mode::Owner, &record(GeoCacheType::Normal, 0, 2, None), 0), None);
        assert_eq!(c.value(Mode::Owner, &record(GeoCacheType::Sponsored, 8, 0, None), 0), None);
        assert_eq!(c.value(Mode::Finder, &record(GeoCacheType::Normal, 0, 0, None), 2), None);
        assert_eq!(c.projected(&record(GeoCacheType::Normal, 2, 0, None).group), None);
    }
}

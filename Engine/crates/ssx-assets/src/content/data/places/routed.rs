use std::cell::OnceCell;
use std::collections::BTreeMap;
use std::sync::Arc;

use ssx_content::data::Class;
use ssx_content::{ContentId, Kind, Layer};

use ssx_formats::attrib::collection::{Collection, DecodedCollection};

use ssx_content::LoadError;
use ssx_content::policy::ClientMods;
use ssx_formats::ghost::GhostFile;

use super::added::{self, Added, Input, StartFacts};
use super::on_map::{self, GhostFacts, MapFacts};
use super::rules::{self, Picture};
use super::{CLASS_GE_DROP, DiscPlaces, KINDS, look, start};
use crate::content::resolve::Found;
use crate::content::store::GameContent;

struct DropGround {
    track: String,
    origin: bool,
    slots: Vec<[f32; 3]>,
    files: Vec<String>,
    terrain: OnceCell<Result<(Vec<crate::terrain::TerrainPiece>, ssx_formats::spdt::SpdtFile), String>>,
}

pub const ADDED_KINDS: [Kind; 4] = [Kind::Range, Kind::Peak, Kind::Event, Kind::Drop];

impl GameContent {
    pub fn disc_places(&self) -> Option<Arc<DiscPlaces>> {
        self.data
            .places
            .disc
            .get_or_init(|| match DiscPlaces::load(self.big_root()) {
                Ok(d) => Some(Arc::new(d)),
                Err(e) => {
                    self.notice(format!("content: the disc's ranges and peaks: {e:#}"));
                    None
                }
            })
            .clone()
    }

    pub(in crate::content) fn mount_places(&self, registry: &mut ssx_content::Registry) -> bool {
        use std::sync::atomic::Ordering::{AcqRel, Acquire};
        if !KINDS.iter().any(|&k| crate::content::store::provides_kind(registry, k))
            || self.data.places.mounted.load(Acquire)
        {
            return false;
        }
        let Some(d) = self.disc_places() else { return false };
        if self.data.places.mounted.swap(true, AcqRel) {
            return false;
        }
        registry.mount(Layer::Base, 0, Box::new(crate::content::store::Shared(d)));
        true
    }

    pub fn added_places(&self) -> Arc<Added> {
        let key = (self.generation(), self.sim_policy() as u8);
        let mut slot = self.data.places.added.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((k, a)) = slot.as_ref()
            && *k == key
        {
            return a.clone();
        }
        let a = Arc::new(crate::content::data::ge_drops::unrouted(|| self.build_added()));
        *slot = Some((key, a.clone()));
        a
    }

    pub fn added_input(&self) -> Input {
        crate::content::data::ge_drops::unrouted(|| self.read_added_input())
    }

    fn read_added_input(&self) -> Input {
        let mut input = Input::default();
        if !ADDED_KINDS.iter().any(|&k| self.packages_provide(k)) {
            return input;
        }
        let (Some(places), Some(events)) = (self.disc_places(), self.disc_events()) else { return input };
        let added = |id: &ContentId| {
            id.namespace() != ssx_content::BASE_NAMESPACE
                || match id.kind() {
                    Kind::Event | Kind::Drop => events.key_of(id).is_none(),
                    _ => places.key_of(id).is_none(),
                }
        };
        let empty = toml::Table::new;
        let pictures = places.peak_pictures();
        for kind in [Kind::Range, Kind::Peak] {
            for id in self.changed_ids(&[kind]).into_iter().filter(|id| added(id)) {
                match self.record_for(&id, empty(), Class::Presentation) {
                    Ok((t, _, _)) if kind == Kind::Range => input.ranges.push((id, t)),
                    Ok((mut t, _, _)) => {
                        self.peak_picture(&id, &places, &pictures, &mut t);
                        input.peaks.push((id, t))
                    }
                    Err(why) => self.notice(format!("content: {id} not added ({why})")),
                }
            }
        }
        let drops: Vec<ContentId> = self.changed_ids(&[Kind::Drop]).into_iter().filter(|id| added(id)).collect();
        let events_added: Vec<ContentId> =
            self.changed_ids(&[Kind::Event]).into_iter().filter(|id| added(id)).collect();
        for id in &drops {
            if !events_added.iter().any(|e| e.namespace() == id.namespace() && e.path() == id.path()) {
                self.notice(format!("content: {id} not added (an added drop comes with its event of the same name)"));
            }
        }
        for id in events_added {
            let event = match self.sim_record(&id, empty()) {
                Ok((t, _, _)) => t,
                Err(why) => {
                    self.info(format!("content: {id} not added under this session's policy ({why})"));
                    continue;
                }
            };
            let drop_id = added::drop_of(&id);
            let drop = drops.contains(&drop_id).then(|| self.sim_record(&drop_id, empty()).ok()).flatten().map(|r| r.0);
            input.events.push((id, event, drop));
        }
        crate::content::data::ge_drops::unrouted(|| self.add_named(&mut input));
        input
    }

    fn peak_picture(
        &self,
        id: &ContentId,
        places: &DiscPlaces,
        pictures: &std::collections::BTreeSet<String>,
        table: &mut toml::Table,
    ) {
        let Some(name) = rules::name_of(places.fields(Kind::Peak), rules::F_PEAK_PICTURE) else { return };
        let value = table.get(name).and_then(toml::Value::as_str).unwrap_or_default().to_string();
        let why = match rules::picture(&value, id, pictures) {
            Picture::Disc => return,
            Picture::Package(tex) => match self.texture(&tex, &ssx_content::texture::Want::PLANE) {
                Ok(_) => match crate::content::textures::ui_image_path(&tex) {
                    Some(path) => {
                        table.insert(name.to_string(), toml::Value::String(path));
                        return;
                    }
                    None => format!("{tex} has no front-end path"),
                },
                Err(e) => format!("{tex}: {e}"),
            },
            Picture::Refused(why) => why,
        };
        self.notice(format!(
            "content: {id}: its picture is not shown ({why}); the disc's {} is",
            rules::PICTURE_FALLBACK
        ));
        table.insert(name.to_string(), toml::Value::String(rules::PICTURE_FALLBACK.into()));
    }

    pub fn added_shadowed(&self, added: &Added, class: u32, key: u32) {
        let id = added.id_of(class, key).map_or_else(String::new, ToString::to_string);
        self.notice(format!("content: {id} not added (its key 0x{key:08x} is a DLC package's)"));
    }

    pub fn routed_places(&self) -> Vec<(u32, u32, Kind, toml::Table)> {
        let Some(places) = self.disc_places().filter(|_| KINDS.iter().any(|&k| self.packages_provide(k))) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for id in self.changed_ids(&KINDS) {
            let (Some(key), Some(class)) = (places.key_of(&id), super::class_of(id.kind())) else { continue };
            let Ok(base) = places.record(&id) else { continue };
            match self.record_for(&id, base.clone(), Class::Presentation) {
                Ok((t, source, _)) if t != base => match places.checked(&id, &t) {
                    Ok(()) => {
                        self.info(format!("content: {id}: from {source}"));
                        out.push((class, key, id.kind(), t));
                    }
                    Err(why) => self.notice(format!("content: {id} not used ({why}); the disc's values are")),
                },
                Ok(_) => {}
                Err(why) => self.notice(format!("content: {id} not used ({why}); the disc's values are")),
            }
        }
        out
    }

    pub(in crate::content) fn dev_added_problem(
        &self,
        source: &ssx_content::PackageSource,
        id: &ContentId,
    ) -> Option<String> {
        use ssx_content::Source as _;
        let (Some(places), Some(events)) = (self.disc_places(), self.disc_events()) else {
            return Some(format!("{id}: the disc's ranges, peaks and events cannot be read"));
        };
        let table = |x: &ContentId| -> Result<Option<toml::Table>, String> {
            if source.manifest.entry(x).is_none() {
                return Ok(None);
            }
            let a = source.load(x).map_err(|e| e.to_string())?;
            a.record().cloned().map(Some).ok_or_else(|| format!("{x}: not a record"))
        };
        let event = match id.kind() {
            Kind::Drop => ContentId::new(id.namespace(), Kind::Event, id.path()).ok()?,
            _ => id.clone(),
        };
        let mut input = self.added_input();
        let edited = match table(&event) {
            Ok(t) => t,
            Err(e) => return Some(e),
        };
        match event.kind() {
            Kind::Range => input.ranges.retain(|(x, _)| *x != event),
            Kind::Peak => input.peaks.retain(|(x, _)| *x != event),
            _ => input.events.retain(|(x, _, _)| *x != event),
        }
        if let Some(t) = edited {
            match event.kind() {
                Kind::Range => input.ranges.push((event.clone(), t)),
                Kind::Peak => input.peaks.push((event.clone(), t)),
                _ => {
                    let drop = match table(&added::drop_of(&event)) {
                        Ok(d) => d,
                        Err(e) => return Some(e),
                    };
                    input.events.push((event.clone(), t, drop));
                }
            }
        }
        crate::content::data::ge_drops::unrouted(|| self.add_named(&mut input));
        let (_, refused) = added::build(&places, &events, &input);
        let mine: Vec<String> = refused
            .iter()
            .filter(|r| r.id == event || r.id == added::drop_of(&event))
            .take(8)
            .map(|r| if r.path.is_empty() { r.why.clone() } else { format!("{}: {}", r.path, r.why) })
            .collect();
        (!mine.is_empty()).then(|| format!("{id}: {}", mine.join("; ")))
    }

    fn build_added(&self) -> Added {
        let input = self.added_input();
        if input.ranges.is_empty() && input.peaks.is_empty() && input.events.is_empty() {
            return Added::default();
        }
        let (Some(places), Some(events)) = (self.disc_places(), self.disc_events()) else { return Added::default() };
        let (out, refused) = added::build(&places, &events, &input);
        for r in refused {
            let at = if r.path.is_empty() { String::new() } else { format!("{}: ", r.path) };
            self.notice(format!("content: {} not added ({at}{})", r.id, r.why));
        }
        for id in out.ids.values() {
            self.info(format!("content: {id}: added"));
        }
        out
    }
}

pub fn route_places(big_root: &std::path::Path, cols: &[Collection], decoded: &mut [DecodedCollection]) {
    let content = GameContent::of(big_root);
    if !KINDS.iter().any(|&k| content.packages_provide(k)) {
        return;
    }
    let Some(places) = content.disc_places() else { return };
    apply_places(&places, &content.routed_places(), cols, decoded, &|n| content.notice(n));
}

pub fn apply_places(
    places: &DiscPlaces,
    changes: &[(u32, u32, Kind, toml::Table)],
    cols: &[Collection],
    decoded: &mut [DecodedCollection],
    notice: &dyn Fn(String),
) {
    for (class, key, kind, table) in changes {
        let Some(i) = cols.iter().position(|c| c.class == *class && c.key == *key) else { continue };
        let Some(d) = decoded.get_mut(i) else { continue };
        let mut own = d.fields.clone();
        match ssx_content::data::vault::apply(places.fields(*kind), &mut own, table, &|c, s| places.ref_of(c, s)) {
            Ok(()) => d.fields = own,
            Err(e) => notice(format!("content: 0x{class:08x}/0x{key:08x}: {e}; the disc's values are")),
        }
    }
}

// PORT(choice): the packages' added events name at most 1 024 replays in all (the disc holds 727 replay files,
// `data/common/ghosts`), each read once under the replay buffer's 290 000 bytes and parsed when the events are added; a
// replay past the count is refused with the reason. The console reads the disc's, a DLC's and the leaderboards' replays.
pub const MAX_NAMED_GHOSTS: usize = 1024;

impl GameContent {
    fn add_named(&self, input: &mut Input) {
        let Some(events) = self.disc_events() else { return };
        let mut maps = Vec::new();
        let mut ghosts = Vec::new();
        let mut titles = Vec::new();
        for (eid, event, drop) in &input.events {
            let own = |id: &ContentId| id.namespace() == eid.namespace();
            let ge = drop.as_ref().map_or("", |d| rules::text(d, &events.drop_fields, rules::F_GE_DROP));
            maps.extend(ge.parse::<ContentId>().ok().filter(|id| id.kind() == Kind::Map && own(id)));
            ghosts.extend(on_map::named_ghosts(event).into_iter().filter(|id| own(id)));
            titles.extend(rules::title_named(event).filter(|id| own(id)));
        }
        for id in titles {
            if let std::collections::btree_map::Entry::Vacant(slot) = input.titles.entry(id) {
                let facts = self.title_text(slot.key()).map(|_| ());
                slot.insert(facts);
            }
        }
        for id in maps {
            if let std::collections::btree_map::Entry::Vacant(slot) = input.maps.entry(id) {
                let facts = self.map_facts(slot.key());
                slot.insert(facts);
            }
        }
        for id in ghosts {
            if input.ghosts.contains_key(&id) {
                continue;
            }
            let facts = match input.ghosts.len() < MAX_NAMED_GHOSTS {
                true => self.ghost_facts(&id),
                false => Err(format!("the packages' events name more than {MAX_NAMED_GHOSTS} replays")),
            };
            input.ghosts.insert(id, facts);
        }
        if !input.ghosts.is_empty() && input.disc_ghosts.is_empty() {
            input.disc_ghosts = crate::ghosts::disc_replay_ids(self.big_root());
        }
        let patched = self.routed_ge_drops().iter().map(|(&k, d)| (k, d.files.clone())).collect();
        if let Some(why) = self.add_drop_facts(input, &patched) {
            self.notice(format!(
                "content: the ge_drops cannot be read ({why}): the added events' ground is not checked"
            ));
        }
    }

    pub(crate) fn add_drop_facts(&self, input: &mut Input, patched: &BTreeMap<u32, Vec<String>>) -> Option<String> {
        let mut unread = None;
        if !input.events.is_empty() && input.drops_without_ground.is_empty() {
            match ssx_rules::vault_db::with_attribdb(self.big_root(), ssx_rules::locators::drops_without_terrain) {
                Ok(set) => input.drops_without_ground = set.into_iter().filter(|k| !patched.contains_key(k)).collect(),
                Err(e) => unread = Some(format!("{e:#}")),
            }
        }
        self.add_budgets(input, patched);
        self.add_looks(input, patched);
        unread
    }

    fn add_budgets(&self, input: &mut Input, patched: &BTreeMap<u32, Vec<String>>) {
        let Some(places) = self.disc_places() else { return };
        let Some(events) = self.disc_events() else { return };
        let keys: Vec<u32> = input
            .events
            .iter()
            .filter_map(|(_, _, drop)| drop.as_ref())
            .filter_map(|d| places.ref_of(CLASS_GE_DROP, rules::text(d, &events.drop_fields, rules::F_GE_DROP)))
            .map(|r| r.collection)
            .filter(|k| *k != 0 && !input.drops_without_ground.contains(k) && !input.drop_budgets.contains_key(k))
            .collect();
        let mut count = |k: u32| self.drop_terrain(k, false).map_err(|e| format!("{e:#}"));
        let counted = rules::budgets(keys, &|k| patched.contains_key(&k), &mut count);
        input.drop_budgets.extend(counted);
    }

    fn add_looks(&self, input: &mut Input, patched: &BTreeMap<u32, Vec<String>>) {
        let Some(places) = self.disc_places() else { return };
        let Some(events) = self.disc_events() else { return };
        let mut grounds: BTreeMap<u32, Result<DropGround, String>> = BTreeMap::new();
        let mut starts = BTreeMap::new();
        let mut slots = BTreeMap::new();
        for (eid, event, drop) in &input.events {
            if let Some(l) = look::lighting_named(event)
                && !input.lightings.contains_key(&l)
            {
                let known = self.map_lighting(&l).is_ok();
                input.lightings.insert(l, known);
            }
            let ge = drop.as_ref().map_or("", |d| rules::text(d, &events.drop_fields, rules::F_GE_DROP));
            let Some(key) = places.ref_of(CLASS_GE_DROP, ge).map(|r| r.collection).filter(|&k| k != 0) else {
                continue;
            };
            let given = start::start_of(event);
            let named = !on_map::named_ghosts(event).is_empty();
            if given.is_none() && !named {
                continue;
            }
            let ground = grounds.entry(key).or_insert_with(|| self.drop_ground(key, patched.get(&key)));
            if let Some((position, heading)) = given {
                let facts = match ground {
                    Ok(g) => self.start_facts(key, g, position, heading),
                    Err(why) => Err((start::START.to_string(), why.clone())),
                };
                starts.insert(eid.clone(), facts);
            }
            if named {
                let from = match (&*ground, starts.get(eid)) {
                    (_, Some(Err(_))) => continue,
                    (_, Some(Ok(f))) => Ok(vec![f.slot.position]),
                    (Err(why), None) => Err(why.clone()),
                    (Ok(g), None) if g.origin => Err(format!(
                        "its ge_drop {ge} reaches no start instance (the game starts it at the origin, 0x82923C10): an \
                         event whose rivals are package replays gives it a `{}`",
                        start::START
                    )),
                    (Ok(g), None) => Ok(g.slots.clone()),
                };
                slots.insert(eid.clone(), from);
            }
        }
        input.starts.extend(starts);
        input.drop_slots.extend(slots);
    }

    fn drop_ground(&self, key: u32, patched: Option<&Vec<String>>) -> Result<DropGround, String> {
        let ge = self.disc_ge_drops().ok_or("the disc's ge_drops cannot be read")?;
        let track = ge.track_of(key).ok_or("its ge_drop names no track")?;
        let big = self.big_root();
        let read = ssx_rules::vault_db::with_track_db_unrouted(big, &track, |db| {
            let origin = ssx_rules::locators::drops_at_origin(db, &track)?.contains(&key);
            let start = ssx_rules::locators::drop_starts(db, &track)?.into_iter().find(|d| d.drop_key == key);
            Ok((origin, start))
        });
        let (origin, start) = read.map_err(|e| format!("the track {track} cannot be read: {e:#}"))?;
        let start = start.ok_or_else(|| format!("the track {track} has no ge_drop {key:08x}"))?;
        let files = patched.cloned().unwrap_or(start.terrain_files);
        let slots = start.slots.iter().map(|s| s.position).collect();
        Ok(DropGround { track, origin, slots, files, terrain: OnceCell::new() })
    }

    fn start_facts(
        &self,
        key: u32,
        ground: &DropGround,
        position: [f32; 3],
        heading: [f32; 3],
    ) -> Result<StartFacts, (String, String)> {
        let at = |f: &str| format!("{}.{f}", start::START);
        if !ground.origin {
            let why = "its ge_drop starts from the slots of a start instance (its own or its track's, sorted by \
                       0x829241C8); a start is given to a drop without one";
            return Err((start::START.to_string(), why.into()));
        }
        if let Some(why) = start::heading_refused(heading) {
            return Err((at("heading"), why));
        }
        let (pieces, grid) = ground
            .terrain
            .get_or_init(|| self.start_ground(&ground.track, &ground.files))
            .as_ref()
            .map_err(|why| (at("position"), why.clone()))?;
        let cages: Vec<&ssx_formats::subd::SubdMesh> = pieces.iter().flat_map(|p| &p.subd.meshes).collect();
        if let Some(why) = start::ground_refused(position, start::first_surface_from_above(&cages, position)) {
            return Err((at("position"), why));
        }
        if !start::strictly_in_bounds(grid, position) {
            let why = "it lies outside its track's bounds (an in-bounds cell of the boundary grid, 0x82CF7A70)";
            return Err((at("position"), why.into()));
        }
        Ok(StartFacts { ge_drop: key, slot: start::slot(position, heading) })
    }

    fn start_ground(
        &self,
        track: &str,
        files: &[String],
    ) -> Result<(Vec<crate::terrain::TerrainPiece>, ssx_formats::spdt::SpdtFile), String> {
        let dir = ssx_rules::data_roots::track_dir(self.big_root(), track)
            .ok_or_else(|| format!("the track {track} is not there"))?;
        let pieces = crate::terrain::load_track_files(&dir, Some(files))
            .map_err(|e| format!("its drop's terrain cannot be read: {e:#}"))?;
        let name = format!("{track}_track_boundary.spdt");
        let path = crate::data_roots::overlay_track_file(track, &name).unwrap_or_else(|| dir.join(&name));
        let bytes = ssx_rules::read::read_file(&path).map_err(|e| format!("its boundary grid {name}: {e:#}"))?;
        let grid = ssx_formats::spdt::SpdtFile::parse(&bytes).map_err(|e| format!("its boundary grid {name}: {e}"))?;
        Ok((pieces, grid))
    }

    fn map_facts(&self, id: &ContentId) -> Result<MapFacts, String> {
        let map = self.map(id).map_err(|e| e.to_string())?;
        self.map_objects(&map.value)?;
        if let Some(l) = &map.value.toml.lighting {
            self.map_lighting(l).map_err(|e| format!("{e:#}"))?;
        }
        on_map::map_facts(self, &map.value)
    }

    fn ghost_facts(&self, id: &ContentId) -> Result<GhostFacts, String> {
        on_map::ghost_facts_of(&self.package_ghost(id).map_err(|e| e.to_string())?.value)
    }

    pub fn package_ghost(&self, id: &ContentId) -> Result<Found<GhostFile>, LoadError> {
        let skip = !matches!(self.sim_policy(), ClientMods::Any);
        let why = "a client mod's, which this session's simulation does not read";
        self.strongest_in(id, move |l| (skip && l == Layer::ClientMods).then_some(why), |_| None)
    }

    pub fn rival_replay(&self, key: u32) -> Option<Result<Arc<GhostFile>, String>> {
        let added = self.added_places();
        let (id, _) = added.ghosts.get(&key)?;
        Some(self.package_ghost(id).map(|f| f.value).map_err(|e| e.to_string()))
    }
}

use super::catalogue::{Category, Dependency, MAX_CATEGORIES, MAX_DEPENDENCIES, MAX_ITEMS, MAX_LIST};
use super::content::{Item, resolve};
use super::reader::Node;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Store {
    categories: Vec<RawCategory>,
    dependencies: Vec<RawDependency>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RawCategory {
    name: Option<String>,
    items: Vec<Option<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RawDependency {
    name: Option<String>,
    show: Option<String>,
    children: Vec<Child>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Child {
    kind: ChildKind,
    id: Option<String>,
    kind_attr: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ChildKind {
    Preclusion,
    Prerequisite,
    Discounted,
}

fn attr(attrs: &[(String, String)], name: &str) -> Option<String> {
    attrs.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone())
}

// PORT(choice): a walker that would read past its root `<extensions>` element refuses the file. The console's walkers
// end only at their end tag or at the document's end (0x829146B8 at `</fifaStore>`, 0x82914010 at `</dependencies>` and
// `</dependency>`, 0x829143E8 at `</categories>` and `</category>`, 0x82902510 at `</voucherOption>`), so a
// `<fifaStore/>` or a `<category name="x"/>` without a later end tag read on into the rest of the document: a hostile
// file's shape.
fn advance(nodes: &[Node<'_>], i: &mut usize, close: &str) -> Result<(), String> {
    *i += 1;
    if *i < nodes.len() { Ok(()) } else { Err(format!("the walk for </{close}> reads past its root <extensions>")) }
}

pub(super) fn extensions(nodes: &[Node<'_>]) -> Result<Vec<Store>, String> {
    let mut stores = Vec::new();
    let mut i = 0;
    loop {
        advance(nodes, &mut i, "extensions")?;
        match nodes[i] {
            Node::End("extensions") if i + 1 == nodes.len() => return Ok(stores),
            Node::End("extensions") => return Err("an inner </extensions> ends the root <extensions> walk".into()),
            Node::Start { name: "fifaStore", .. } => stores.push(dispatch(nodes, &mut i)?),
            Node::Start { name: "voucherOption", .. } => loop {
                advance(nodes, &mut i, "voucherOption")?;
                if matches!(nodes[i], Node::End("voucherOption")) {
                    break;
                }
            },
            _ => {}
        }
    }
}

fn dispatch(nodes: &[Node<'_>], i: &mut usize) -> Result<Store, String> {
    let mut store = Store::default();
    loop {
        advance(nodes, i, "fifaStore")?;
        match nodes[*i] {
            Node::End("fifaStore") => return Ok(store),
            Node::Start { name: "dependencies", .. } => dependencies(nodes, i, &mut store)?,
            Node::Start { name: "categories", .. } => categories(nodes, i, &mut store)?,
            _ => {}
        }
    }
}

fn dependencies(nodes: &[Node<'_>], i: &mut usize, store: &mut Store) -> Result<(), String> {
    loop {
        advance(nodes, i, "dependencies")?;
        let attrs = match nodes[*i] {
            Node::End("dependencies") => return Ok(()),
            Node::Start { name: "dependency", attrs, .. } => attrs,
            _ => continue,
        };
        let mut d = RawDependency { name: attr(attrs, "name"), show: attr(attrs, "show"), children: Vec::new() };
        loop {
            advance(nodes, i, "dependency")?;
            let (kind, attrs) = match nodes[*i] {
                Node::End("dependency") => break,
                Node::Start { name: "preclusion", attrs, .. } => (ChildKind::Preclusion, attrs),
                Node::Start { name: "prerequisite", attrs, .. } => (ChildKind::Prerequisite, attrs),
                Node::Start { name: "discounted", attrs, .. } => (ChildKind::Discounted, attrs),
                _ => continue,
            };
            let kind_attr = (kind == ChildKind::Prerequisite).then(|| attr(attrs, "type")).flatten();
            d.children.push(Child { kind, id: attr(attrs, "id"), kind_attr });
        }
        store.dependencies.push(d);
    }
}

fn categories(nodes: &[Node<'_>], i: &mut usize, store: &mut Store) -> Result<(), String> {
    loop {
        advance(nodes, i, "categories")?;
        let attrs = match nodes[*i] {
            Node::End("categories") => return Ok(()),
            Node::Start { name: "category", attrs, .. } => attrs,
            _ => continue,
        };
        let mut k = RawCategory { name: attr(attrs, "name"), items: Vec::new() };
        loop {
            advance(nodes, i, "category")?;
            match nodes[*i] {
                Node::End("category") => break,
                Node::Start { name: "item", attrs, .. } => k.items.push(attr(attrs, "id")),
                _ => {}
            }
        }
        store.categories.push(k);
    }
}

#[derive(Clone, Copy)]
pub(super) enum Base<'a> {
    Items(&'a [Item<'a>]),
    Empty,
    Stale,
}

// PORT(choice): a missing attribute refuses the file, and so does a lookup over stale lists. On the console the first
// read address 0 (no null test on the way to 0x82372E58); the second read the id through the old wrappers' entry
// pointers: 0 from a fresh entry not yet filled, an old entry's id past the new count, or freed memory when the vector
// grew.
fn lookup(base: Base<'_>, name: Option<&str>, what: &str) -> Result<u32, String> {
    let name = name.ok_or_else(|| format!("{what} without its attribute (DIME +0xB8 read address 0)"))?;
    match base {
        Base::Items(items) => Ok(resolve(items, name).unwrap_or(u32::MAX)),
        Base::Empty => Ok(u32::MAX),
        Base::Stale => Err(format!(
            "{what} looked up before the file's <content> ended, over the previous catalogue's lists (0x8290BC18 reset \
             their entries)"
        )),
    }
}

fn insert(list: &mut Vec<u32>, id: u32) -> Result<(), String> {
    let at = list.partition_point(|&k| (k as i32) < (id as i32));
    if list.get(at) != Some(&id) {
        if list.len() >= MAX_LIST {
            return Err(format!("a dependency list of more than {MAX_LIST} ids"));
        }
        list.insert(at, id);
    }
    Ok(())
}

impl Store {
    pub(super) fn resolve(&self, base: Base<'_>) -> Result<(Vec<Category>, Vec<Dependency>), String> {
        let mut categories = Vec::new();
        for k in &self.categories {
            if categories.len() >= MAX_CATEGORIES {
                return Err(format!("more than {MAX_CATEGORIES} categories"));
            }
            let name = k.name.clone().ok_or("a <category> without a name (0x82FEE550 read address 0)")?;
            if k.items.len() > MAX_ITEMS {
                return Err(format!("a category with more than {MAX_ITEMS} items"));
            }
            let mut items = Vec::new();
            for item in &k.items {
                let id = lookup(base, item.as_deref(), "an <item>")?;
                if id != u32::MAX {
                    items.push(id);
                }
            }
            categories.push(Category { name, items });
        }
        let mut deps: Vec<Dependency> = Vec::new();
        for d in &self.dependencies {
            let id = lookup(base, d.name.as_deref(), "a <dependency>")?;
            let at = deps.partition_point(|r| (r.id as i32) < (id as i32));
            if deps.get(at).is_none_or(|r| r.id != id) {
                if deps.len() >= MAX_DEPENDENCIES {
                    return Err(format!("more than {MAX_DEPENDENCIES} dependency records"));
                }
                deps.insert(at, Dependency { id, ..Dependency::default() });
            }
            let record = &mut deps[at];
            if d.show.as_deref().is_some_and(|s| s.len() >= 4 && s.as_bytes()[..4].eq_ignore_ascii_case(b"true")) {
                record.show = true;
            }
            if id == u32::MAX {
                continue;
            }
            for c in &d.children {
                let child = lookup(base, c.id.as_deref(), "a dependency's child")?;
                if child == u32::MAX {
                    continue;
                }
                let list = match c.kind {
                    ChildKind::Preclusion => &mut record.preclusions,
                    ChildKind::Discounted => &mut record.discounts,
                    ChildKind::Prerequisite => {
                        let kind = c
                            .kind_attr
                            .as_deref()
                            .ok_or("a <prerequisite> without a type (0x82FF0250 read address 0)")?;
                        if kind.as_bytes().eq_ignore_ascii_case(b"or") { &mut record.or } else { &mut record.and }
                    }
                };
                insert(list, child)?;
            }
        }
        Ok((categories, deps))
    }
}

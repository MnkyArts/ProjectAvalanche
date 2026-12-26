use std::collections::{HashMap, HashSet, VecDeque};

use super::{Journal, Left, Written};
use crate::avm1::Vm;
use crate::avm1::object::{FuncCode, Kind, ObjId, Property};
use crate::avm1::value::{Str, Value};
use crate::library::MovieId;

// PORT(choice): 12 names deep, 65 536 objects: the decompiled framework and views (19 movies, 177 guarded class
// names) define classes at most four names deep (`ux.view.component.Column`); the walk only finds the names still
// holding a stopped movie's functions. The console has no package movies to undo.
const MAX_DEPTH: usize = 12;
const MAX_OBJECTS: usize = 1 << 16;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Undone {
    pub restored: usize,
    pub removed: usize,
    pub classes_restored: usize,
    pub classes_removed: usize,
}

impl Undone {
    pub fn any(&self) -> bool {
        *self != Undone::default()
    }
}

impl std::fmt::Display for Undone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} names restored, {} removed; {} class registrations restored, {} removed",
            self.restored, self.removed, self.classes_restored, self.classes_removed
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Node {
    Namespace,
    Class,
    Prototype,
}

fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Undefined, Value::Undefined) | (Value::Null, Value::Null) => true,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Number(x), Value::Number(y)) => x.to_bits() == y.to_bits(),
        (Value::String(x), Value::String(y)) => x == y,
        (Value::Object(x), Value::Object(y)) => x == y,
        _ => false,
    }
}

impl Vm {
    // PORT(choice): a stopped package movie's names are put back (overwritten ones restored, its own removed, a name
    // written by others since left), so the disc's guarded class definitions and `Object.registerClass` find their
    // names again; the console runs no package movies and never stops one.
    pub fn undo_globals(&mut self, movie: MovieId) -> Undone {
        let mut out = Undone::default();
        let mut journal = self.sandbox.journals.remove(&movie).unwrap_or_default();
        let mut removals: HashMap<ObjId, HashSet<Str>> = HashMap::new();
        for ((o, name), w) in std::mem::take(&mut journal.props) {
            if self.put_back(o, &name, w, movie, &mut out) {
                removals.entry(o).or_default().insert(name);
            }
        }
        for o in self.global_names() {
            if let Some(obj) = self.heap.get(o) {
                let names = obj.props.iter().filter(|(_, p)| self.is_function_of(&p.value, movie)).map(|(k, _)| k);
                let names: Vec<Str> = names.cloned().collect();
                removals.entry(o).or_default().extend(names);
            }
        }
        for (o, names) in removals {
            if let Some(obj) = self.heap.get_mut(o) {
                let before = obj.props.len();
                obj.props.retain(|k, _| !names.contains(k));
                out.removed += before - obj.props.len();
            }
        }
        self.undo_classes(&mut journal, movie, &mut out);
        out
    }

    fn put_back(
        &mut self,
        o: ObjId,
        name: &Str,
        w: Written<Option<Property>, Left>,
        movie: MovieId,
        out: &mut Undone,
    ) -> bool {
        let current = self.heap.get(o).and_then(|x| x.props.get(name)).cloned();
        let left = match (&w.last, &current) {
            (Left::Value(v), Some(p)) => p.accessor.is_none() && same(&p.value, v),
            (Left::Accessor(g), Some(p)) => p.accessor.as_ref().is_some_and(|a| same(&a.0, g)),
            (Left::Deleted, None) => true,
            _ => false,
        };
        if !left {
            return false;
        }
        match w.before {
            Some(p) => {
                if let Some(x) = self.heap.get_mut(o) {
                    x.props.insert(name.clone(), p);
                    out.restored += 1;
                }
                false
            }
            None => !current.as_ref().is_some_and(|p| self.holds_others(&p.value, movie)),
        }
    }

    fn undo_classes(&mut self, journal: &mut Journal, movie: MovieId, out: &mut Undone) {
        for (name, w) in std::mem::take(&mut journal.classes) {
            let left = match (&w.last, self.classes.get(&name)) {
                (Some(v), Some(c)) => same(v, c),
                (None, None) => true,
                _ => false,
            };
            if !left {
                continue;
            }
            match w.before {
                Some(v) => {
                    self.classes.insert(name, v);
                    out.classes_restored += 1;
                }
                None => {
                    self.classes.remove(&name);
                    out.classes_removed += 1;
                }
            }
        }
        let gone: Vec<Str> =
            self.classes.iter().filter(|(_, v)| self.is_function_of(v, movie)).map(|(k, _)| k.clone()).collect();
        for k in gone {
            self.classes.remove(&k);
            out.classes_removed += 1;
        }
    }

    fn is_function_of(&self, v: &Value, movie: MovieId) -> bool {
        let Value::Object(o) = v else { return false };
        match self.heap.get(*o).and_then(|x| x.func()).map(|f| &f.code) {
            Some(FuncCode::Avm(af)) => af.movie == movie,
            _ => false,
        }
    }

    fn holds_others(&self, v: &Value, movie: MovieId) -> bool {
        let Value::Object(o) = v else { return false };
        let Some(obj) = self.heap.get(*o) else { return false };
        if !matches!(obj.kind, Kind::Plain) {
            return false;
        }
        obj.props.iter().any(|(_, p)| match &p.value {
            Value::Object(c) => match self.heap.get(*c) {
                Some(x) => match x.func().map(|f| &f.code) {
                    Some(FuncCode::Avm(af)) => af.movie != movie,
                    Some(_) => false,
                    None => x.made_by != Some(movie),
                },
                None => false,
            },
            _ => false,
        })
    }

    fn global_names(&self) -> Vec<ObjId> {
        let object_proto = self.protos.object;
        let mut seen = HashSet::from([self.global]);
        let mut out = vec![self.global];
        let mut queue = VecDeque::from([(self.global, Node::Namespace, 0usize)]);
        while let Some((o, node, depth)) = queue.pop_front() {
            if depth >= MAX_DEPTH {
                continue;
            }
            let Some(obj) = self.heap.get(o) else { continue };
            for (name, p) in obj.props.iter() {
                let Value::Object(c) = p.value else { continue };
                if seen.len() >= MAX_OBJECTS || seen.contains(&c) {
                    continue;
                }
                let Some(child) = self.heap.get(c) else { continue };
                let next = match node {
                    Node::Namespace if child.func().is_some() => Some(Node::Class),
                    Node::Namespace
                        if matches!(child.kind, Kind::Plain)
                            && matches!(child.proto, Value::Object(p) if p == object_proto) =>
                    {
                        Some(Node::Namespace)
                    }
                    Node::Class if &**name == "prototype" && matches!(child.kind, Kind::Plain) => Some(Node::Prototype),
                    _ => None,
                };
                if let Some(n) = next {
                    seen.insert(c);
                    out.push(c);
                    queue.push_back((c, n, depth + 1));
                }
            }
        }
        out
    }
}

use std::collections::HashMap;

use super::InstanceId;
use crate::library::MovieId;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Node {
    movie: MovieId,
    imported: bool,
    sprites: u32,
}

#[derive(Clone, Debug, Default)]
pub(super) struct RootNodes {
    nodes: Vec<Node>,
    held: HashMap<InstanceId, (MovieId, bool)>,
}

impl RootNodes {
    pub(super) fn assign(&mut self, id: InstanceId, movie: MovieId, imported: bool) {
        match self.nodes.iter_mut().find(|n| n.movie == movie && n.imported == imported) {
            Some(n) => n.sprites += 1,
            None => self.nodes.push(Node { movie, imported, sprites: 1 }),
        }
        if let Some(old) = self.held.insert(id, (movie, imported)) {
            self.let_go(old);
        }
    }

    pub(super) fn release(&mut self, id: InstanceId) {
        if let Some(old) = self.held.remove(&id) {
            self.let_go(old);
        }
    }

    fn let_go(&mut self, (movie, imported): (MovieId, bool)) {
        if let Some(i) = self.nodes.iter().position(|n| n.movie == movie && n.imported == imported) {
            self.nodes[i].sprites -= 1;
            if self.nodes[i].sprites == 0 {
                self.nodes.remove(i);
            }
        }
    }

    pub(super) fn head_first(&self) -> Vec<MovieId> {
        self.nodes.iter().rev().map(|n| n.movie).collect()
    }
}

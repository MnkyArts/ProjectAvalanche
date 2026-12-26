use glam::Vec3;
use ssx_formats::vmx;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Trail {
    slots: Vec<Option<Vec3>>,
    len: usize,
}

impl Trail {
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn point(&self, i: usize) -> Option<Vec3> {
        if i < self.len { self.slots.get(i).copied().flatten() } else { None }
    }

    pub fn slot(&self, i: usize) -> Option<Vec3> {
        self.slots.get(i).copied().flatten()
    }

    pub fn push(&mut self, p: Vec3) {
        if self.len == self.slots.len() {
            let capacity = (self.len * 2).max(1);
            self.slots.truncate(self.len);
            self.slots.resize(capacity, None);
        }
        self.slots[self.len] = Some(p);
        self.len += 1;
    }

    pub fn erase_first(&mut self) {
        if self.len == 0 {
            return;
        }
        self.slots.copy_within(1..self.len, 0);
        self.len -= 1;
    }

    pub fn truncate_after(&mut self, keep: usize) {
        while self.len > keep + 1 {
            self.slots.copy_within(keep + 2..self.len, keep + 1);
            self.len -= 1;
        }
    }

    pub fn clear(&mut self) {
        self.len = 0;
    }

    pub fn length(&self, from: usize, to: usize) -> f32 {
        let mut sum = 0.0f32;
        let mut i = from;
        while i != to && i + 1 < self.len {
            let (Some(a), Some(b)) = (self.point(i), self.point(i + 1)) else { break };
            sum += length(sub(b, a));
            i += 1;
        }
        sum
    }
}

pub fn length(v: Vec3) -> f32 {
    let d2 = vmx::dot3(v.to_array(), v.to_array());
    if vmx::eq(0.0, d2) { 0.0 } else { vmx::mul(d2, vmx::rsqrt(d2)) }
}

pub fn sub(a: Vec3, b: Vec3) -> Vec3 {
    Vec3::new(vmx::sub(a.x, b.x), vmx::sub(a.y, b.y), vmx::sub(a.z, b.z))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_slots_follow_the_consoles_vector() {
        let mut t = Trail::default();
        for x in 0..5 {
            t.push(Vec3::new(x as f32, 0.0, 0.0));
        }
        assert_eq!((t.len(), t.slot(5)), (5, None));
        t.truncate_after(1);
        let last = Some(Vec3::new(4.0, 0.0, 0.0));
        assert_eq!((t.len(), t.slot(2), t.slot(4)), (2, last, last));
        t.erase_first();
        assert_eq!((t.point(0), t.slot(1)), (Some(Vec3::new(1.0, 0.0, 0.0)), Some(Vec3::new(1.0, 0.0, 0.0))));
        t.clear();
        assert_eq!(t.slot(0), Some(Vec3::new(1.0, 0.0, 0.0)));
        assert_eq!(t.length(0, 0), 0.0);
    }
}

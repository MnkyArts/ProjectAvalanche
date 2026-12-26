use ssx_formats::attrib::fnv1;

use crate::events::UiDropRecord;

pub const TEMPLATE: u32 = 0xAF44_F70D;

pub const DROP_TYPE: i32 = 2;

pub const POOL: usize = 1024;

pub const NAME_PREFIX_BYTES: usize = 0x36;

pub fn name(title: &[u8]) -> Vec<u8> {
    b"QS_".iter().chain(title).copied().collect()
}

// PORT(choice): the port steps the counter for the two callers of FUN_83140BB8 it has, the quick-select drops
// (FUN_82EACB78, class ui_drop) and the live events' generated drops (FUN_82EACD70 from 0x82413220 and 0x824160E0,
// class ui_drop), in the order it makes them. The console's other three callers make run-time collections the port
// does not have: FUN_82932248 (name "modified", class word 0x83829A70; from FUN_82933760, vtable entry 0x82109CCC),
// the vtable method 0x83142250 (no direct caller) and FUN_83143330 (dynamic_root, Dynamic scene, Dynamic node,
// from 0x82FFF770 … 0x83000200). Each of their tries the console makes before a quick-select or generated drop adds 1
// to that drop's digits and changes its key; a session that made none has the port's keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Counter(pub u32);

impl Default for Counter {
    fn default() -> Self {
        Counter(1)
    }
}

impl Counter {
    pub fn key(&mut self, name: &[u8], taken: impl Fn(u32) -> bool) -> u32 {
        let name = name.split(|&b| b == 0).next().unwrap_or_default();
        let mut cursor = 0;
        loop {
            let n = self.0;
            self.0 = n.wrapping_add(1);
            let end = name.len().min(cursor + NAME_PREFIX_BYTES);
            let mut tried = name.get(cursor..end).unwrap_or_default().to_vec();
            cursor = end;
            tried.push(b'_');
            tried.extend(format!("{n:08x}").bytes());
            let key = fnv1(&tried);
            if key != 0 && !taken(key) {
                return key;
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct QuickSelectDrop {
    pub key: u32,
    pub ge_drop: u32,
}

impl QuickSelectDrop {
    pub fn record(&self, template: &UiDropRecord) -> UiDropRecord {
        UiDropRecord {
            name: format!("{:08x}", self.key),
            key: self.key,
            drop_key: self.ge_drop,
            kind: DROP_TYPE,
            ..template.clone()
        }
    }
}

pub fn ge_drop_order(class_order: &[u32], title: impl Fn(u32) -> Vec<u8>) -> Vec<u32> {
    let mut v: Vec<(u32, Vec<u8>)> = class_order.iter().take(POOL).map(|&k| (k, title(k))).collect();
    eastl_sort(&mut v, |a, b| a.1 < b.1);
    v.into_iter().map(|(k, _)| k).collect()
}

pub fn eastl_sort<T: Clone>(v: &mut [T], less: impl Fn(&T, &T) -> bool) {
    let n = v.len();
    if n == 0 {
        return;
    }
    let bits = usize::BITS - n.leading_zeros();
    let depth = (bits as usize) * 2 - 2;
    quick_sort_impl(v, 0, n, depth, &less);
    if n > THRESHOLD {
        insertion_sort(v, 0, THRESHOLD, &less);
        unguarded_insertion_sort(v, THRESHOLD, n, &less);
    } else {
        insertion_sort(v, 0, n, &less);
    }
}

const THRESHOLD: usize = 28;

fn quick_sort_impl<T: Clone>(
    v: &mut [T],
    first: usize,
    mut last: usize,
    mut depth: usize,
    less: &impl Fn(&T, &T) -> bool,
) {
    while last - first > THRESHOLD && depth > 0 {
        let mid = first + (last - first) / 2;
        let pivot = median(&v[first], &v[mid], &v[last - 1], less).clone();
        let pos = partition(v, first, last, &pivot, less);
        depth -= 1;
        quick_sort_impl(v, pos, last, depth, less);
        last = pos;
    }
    if depth == 0 {
        heap_sort(v, first, last, less);
    }
}

fn median<'a, T>(a: &'a T, b: &'a T, c: &'a T, less: &impl Fn(&T, &T) -> bool) -> &'a T {
    if less(a, b) {
        if less(b, c) {
            b
        } else if less(a, c) {
            c
        } else {
            a
        }
    } else if less(a, c) {
        a
    } else if less(b, c) {
        c
    } else {
        b
    }
}

fn partition<T>(v: &mut [T], mut first: usize, mut last: usize, pivot: &T, less: &impl Fn(&T, &T) -> bool) -> usize {
    loop {
        while less(&v[first], pivot) {
            first += 1;
        }
        last -= 1;
        while less(pivot, &v[last]) {
            last -= 1;
        }
        if first >= last {
            return first;
        }
        v.swap(first, last);
        first += 1;
    }
}

fn insertion_sort<T: Clone>(v: &mut [T], first: usize, last: usize, less: &impl Fn(&T, &T) -> bool) {
    for i in first + 1..last {
        let value = v[i].clone();
        let mut j = i;
        while j != first && less(&value, &v[j - 1]) {
            v[j] = v[j - 1].clone();
            j -= 1;
        }
        v[j] = value;
    }
}

fn unguarded_insertion_sort<T: Clone>(v: &mut [T], first: usize, last: usize, less: &impl Fn(&T, &T) -> bool) {
    for i in first..last {
        let value = v[i].clone();
        let mut j = i;
        while j > 0 && less(&value, &v[j - 1]) {
            v[j] = v[j - 1].clone();
            j -= 1;
        }
        v[j] = value;
    }
}

fn heap_sort<T: Clone>(v: &mut [T], first: usize, last: usize, less: &impl Fn(&T, &T) -> bool) {
    let h = &mut v[first..last];
    let n = h.len();
    if n >= 2 {
        let mut parent = (n - 2) / 2 + 1;
        loop {
            parent -= 1;
            let value = h[parent].clone();
            adjust_heap(h, parent, n, parent, value, less);
            if parent == 0 {
                break;
            }
        }
    }
    let mut end = n;
    while end > 1 {
        let bottom = h[end - 1].clone();
        h[end - 1] = h[0].clone();
        adjust_heap(h, 0, end - 1, 0, bottom, less);
        end -= 1;
    }
}

fn adjust_heap<T: Clone>(
    h: &mut [T],
    top: usize,
    size: usize,
    mut pos: usize,
    value: T,
    less: &impl Fn(&T, &T) -> bool,
) {
    let mut child = 2 * pos + 2;
    while child < size {
        if less(&h[child], &h[child - 1]) {
            child -= 1;
        }
        h[pos] = h[child].clone();
        pos = child;
        child = 2 * child + 2;
    }
    if child == size {
        h[pos] = h[child - 1].clone();
        pos = child - 1;
    }
    while pos > top {
        let parent = (pos - 1) / 2;
        if !less(&h[parent], &value) {
            break;
        }
        h[pos] = h[parent].clone();
        pos = parent;
    }
    h[pos] = value;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_is_cut_before_the_counter() {
        let mut c = Counter::default();
        assert_eq!(c.key(&name(b"TXT_NM_DRP_ALPS_1_1"), |_| false), fnv1(b"QS_TXT_NM_DRP_ALPS_1_1_00000001"));
        let mut long = b"QS_".to_vec();
        long.extend([b'A'; 80]);
        let mut c = Counter(0xBEEF);
        let mut want = long[..NAME_PREFIX_BYTES].to_vec();
        want.extend(b"_0000beef");
        assert_eq!(c.key(&long, |_| false), fnv1(&want));
        let mut c = Counter(0);
        assert_eq!(c.key(&name(b""), |_| false), fnv1(b"QS__00000000"));
        assert_eq!(c.key(b"A\0B", |_| false), fnv1(b"A_00000001"), "the copy stops at the NUL");
    }

    #[test]
    fn a_taken_key_takes_the_next_counter() {
        let first = fnv1(b"QS_T_00000001");
        let mut c = Counter::default();
        assert_eq!(c.key(&name(b"T"), |_| false), first);
        assert_eq!(c, Counter(2));
        let mut c = Counter::default();
        let k = c.key(&name(b"T"), |k| k == first);
        assert_eq!((k, c), (fnv1(b"_00000002"), Counter(3)));
        let mut long = vec![b'B'; NAME_PREFIX_BYTES];
        long.extend(b"tail");
        let mut c = Counter::default();
        let mut head = long[..NAME_PREFIX_BYTES].to_vec();
        head.extend(b"_00000001");
        let taken = fnv1(&head);
        assert_eq!(c.key(&long, |k| k == taken), fnv1(b"tail_00000002"));
    }

    #[test]
    fn the_counter_wraps_and_names_the_first_generated_drop() {
        let mut c = Counter(u32::MAX);
        assert_eq!(c.key(b"x", |_| false), fnv1(b"x_ffffffff"));
        assert_eq!(c, Counter(0));
        let mut c = Counter::default();
        assert_eq!(c.key(b"generated_liveevent_drop", |_| false), 0xBBDB_ABA1);
    }

    #[test]
    fn the_sort_sorts() {
        for n in [0usize, 1, 2, 5, 28, 29, 30, 64, 205, 1024, 1500] {
            let mut v: Vec<u32> = (0..n as u32).map(|i| i.wrapping_mul(2_654_435_761) % 997).collect();
            let mut want = v.clone();
            want.sort_unstable();
            eastl_sort(&mut v, |a, b| a < b);
            assert_eq!(v, want, "{n} elements");
        }
        let mut v = vec![(1, 'a'), (0, 'b'), (1, 'c'), (0, 'd')];
        eastl_sort(&mut v, |a, b| a.0 < b.0);
        assert_eq!(v, [(0, 'b'), (0, 'd'), (1, 'a'), (1, 'c')]);
    }

    #[test]
    fn the_heap_sort_sorts() {
        let mut v: Vec<u32> = (0..100).map(|i: u32| i.wrapping_mul(40_503) % 101).collect();
        let mut want = v.clone();
        want.sort_unstable();
        heap_sort(&mut v, 0, 100, &|a: &u32, b: &u32| a < b);
        assert_eq!(v, want);
    }

    #[test]
    fn the_ge_drops_are_capped_and_sorted_by_title() {
        let keys: Vec<u32> = (0..1100).collect();
        let order = ge_drop_order(&keys, |k| format!("T{:04}", 2000 - k).into_bytes());
        assert_eq!(order.len(), POOL);
        assert_eq!((order[0], order[POOL - 1]), (1023, 0));
    }

    #[test]
    fn the_clone_keeps_the_templates_fields() {
        let t = UiDropRecord {
            name: String::new(),
            key: TEMPLATE,
            drop_key: 0,
            event_type: Some(crate::events::EventType::TrickScore),
            scripts: vec!["eventtype_trick.lua".into()],
            avalanche_scripts: Vec::new(),
            required_equipment: Vec::new(),
            forced: [0; 6],
            slot_counts: None,
            title: None,
            body: None,
            parameter: 0,
            kind: -1,
            places: None,
            goal: None,
        };
        let r = QuickSelectDrop { key: 0x1234_5678, ge_drop: 0xAEA2_72AC }.record(&t);
        assert_eq!((r.name.as_str(), r.key, r.drop_key, r.kind), ("12345678", 0x1234_5678, 0xAEA2_72AC, DROP_TYPE));
        assert_eq!((r.event_type, r.scripts), (t.event_type, t.scripts));
    }
}

const QUICK_SORT_LIMIT: usize = 28;

pub fn sort<T: Clone>(v: &mut [T], less: impl Fn(&T, &T) -> bool) {
    if v.is_empty() {
        return;
    }
    let count = 2 * v.len().ilog2();
    quick_sort(v, count, &less);
    if v.len() > QUICK_SORT_LIMIT {
        insertion_sort(&mut v[..QUICK_SORT_LIMIT], &less);
        for i in QUICK_SORT_LIMIT..v.len() {
            insert(v, i, &less);
        }
    } else {
        insertion_sort(v, &less);
    }
}

fn quick_sort<T: Clone>(v: &mut [T], mut count: u32, less: &impl Fn(&T, &T) -> bool) {
    let mut last = v.len();
    while last > QUICK_SORT_LIMIT && count > 0 {
        let pivot = v[median(v, 0, last / 2, last - 1, less)].clone();
        let split = partition(&mut v[..last], &pivot, less);
        count -= 1;
        quick_sort(&mut v[split..last], count, less);
        last = split;
    }
    if count == 0 {
        heap_sort(&mut v[..last], less);
    }
}

fn median<T>(v: &[T], a: usize, b: usize, c: usize, less: &impl Fn(&T, &T) -> bool) -> usize {
    if !less(&v[a], &v[b]) {
        if less(&v[a], &v[c]) {
            a
        } else if less(&v[b], &v[c]) {
            c
        } else {
            b
        }
    } else if !less(&v[b], &v[c]) {
        if !less(&v[a], &v[c]) { a } else { c }
    } else {
        b
    }
}

fn partition<T>(v: &mut [T], pivot: &T, less: &impl Fn(&T, &T) -> bool) -> usize {
    let (mut first, mut last) = (0, v.len());
    loop {
        while first < v.len() && less(&v[first], pivot) {
            first += 1;
        }
        last = last.saturating_sub(1);
        while last > 0 && less(pivot, &v[last]) {
            last -= 1;
        }
        if last <= first {
            return first;
        }
        v.swap(first, last);
        first += 1;
    }
}

fn insertion_sort<T: Clone>(v: &mut [T], less: &impl Fn(&T, &T) -> bool) {
    for i in 1..v.len() {
        insert(v, i, less);
    }
}

fn insert<T: Clone>(v: &mut [T], i: usize, less: &impl Fn(&T, &T) -> bool) {
    let value = v[i].clone();
    let mut j = i;
    while j > 0 && less(&value, &v[j - 1]) {
        v[j] = v[j - 1].clone();
        j -= 1;
    }
    v[j] = value;
}

fn heap_sort<T: Clone>(v: &mut [T], less: &impl Fn(&T, &T) -> bool) {
    let size = v.len();
    if size >= 2 {
        let mut parent = (size - 2) / 2 + 1;
        while parent != 0 {
            parent -= 1;
            let value = v[parent].clone();
            adjust_heap(v, parent, size, parent, value, less);
        }
    }
    let mut last = size;
    while last > 1 {
        last -= 1;
        let bottom = v[last].clone();
        v[last] = v[0].clone();
        adjust_heap(v, 0, last, 0, bottom, less);
    }
}

fn adjust_heap<T: Clone>(
    v: &mut [T],
    top: usize,
    size: usize,
    mut position: usize,
    value: T,
    less: &impl Fn(&T, &T) -> bool,
) {
    let mut child = 2 * position + 2;
    while child < size {
        if less(&v[child], &v[child - 1]) {
            child -= 1;
        }
        v[position] = v[child].clone();
        position = child;
        child = 2 * child + 2;
    }
    if child == size {
        v[position] = v[child - 1].clone();
        position = child - 1;
    }
    while position > top {
        let parent = (position - 1) / 2;
        if !less(&v[parent], &value) {
            break;
        }
        v[position] = v[parent].clone();
        position = parent;
    }
    v[position] = value;
}

#[cfg(test)]
mod tests {
    use super::heap_sort;

    #[test]
    fn the_heap_sort_of_a_used_up_recursion_count_sorts() {
        for n in [0u32, 1, 2, 3, 7, 28, 29, 100] {
            let mut v: Vec<u32> = (0..n).map(|i| (i * 7919) % 31).collect();
            heap_sort(&mut v, &|a: &u32, b: &u32| a < b);
            assert!(v.windows(2).all(|w| w[0] <= w[1]), "{n}: {v:?}");
        }
    }
}

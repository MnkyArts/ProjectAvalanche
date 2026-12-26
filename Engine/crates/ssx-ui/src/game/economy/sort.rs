const LIMIT: usize = 28;

pub fn sort<T: Copy>(v: &mut [T], less: &dyn Fn(&T, &T) -> bool) {
    if v.is_empty() {
        return;
    }
    let bits = usize::BITS - v.len().leading_zeros();
    quick(v, 0, v.len(), (bits as i64) * 2 - 2, less);
    if v.len() > LIMIT {
        insertion(&mut v[..LIMIT], less);
        unguarded(v, LIMIT, less);
    } else {
        insertion(v, less);
    }
}

fn quick<T: Copy>(v: &mut [T], first: usize, mut last: usize, mut depth: i64, less: &dyn Fn(&T, &T) -> bool) {
    while last - first > LIMIT && depth > 0 {
        let n = last - first;
        let pivot = v[median(v, first, first + n / 2, last - 1, less)];
        let position = partition(v, first, last, pivot, less);
        depth -= 1;
        quick(v, position, last, depth, less);
        last = position;
    }
    if depth == 0 {
        heap_sort(&mut v[first..last], less);
    }
}

fn median<T>(v: &[T], a: usize, b: usize, c: usize, less: &dyn Fn(&T, &T) -> bool) -> usize {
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

fn partition<T: Copy>(
    v: &mut [T],
    mut first: usize,
    mut last: usize,
    pivot: T,
    less: &dyn Fn(&T, &T) -> bool,
) -> usize {
    loop {
        while less(&v[first], &pivot) {
            first += 1;
        }
        last -= 1;
        while less(&pivot, &v[last]) {
            last -= 1;
        }
        if last <= first {
            return first;
        }
        v.swap(first, last);
        first += 1;
    }
}

fn insertion<T: Copy>(v: &mut [T], less: &dyn Fn(&T, &T) -> bool) {
    for i in 1..v.len() {
        let x = v[i];
        let mut j = i;
        while j > 0 && less(&x, &v[j - 1]) {
            v[j] = v[j - 1];
            j -= 1;
        }
        v[j] = x;
    }
}

fn unguarded<T: Copy>(v: &mut [T], from: usize, less: &dyn Fn(&T, &T) -> bool) {
    for i in from..v.len() {
        let x = v[i];
        let mut j = i;
        while j > 0 && less(&x, &v[j - 1]) {
            v[j] = v[j - 1];
            j -= 1;
        }
        v[j] = x;
    }
}

fn heap_sort<T: Copy>(v: &mut [T], less: &dyn Fn(&T, &T) -> bool) {
    let n = v.len();
    if n >= 2 {
        let mut parent = (n - 2) / 2 + 1;
        loop {
            parent -= 1;
            let x = v[parent];
            adjust(v, parent, n, parent, x, less);
            if parent == 0 {
                break;
            }
        }
    }
    let mut size = n;
    while size > 1 {
        let x = v[size - 1];
        v[size - 1] = v[0];
        adjust(v, 0, size - 1, 0, x, less);
        size -= 1;
    }
}

fn adjust<T: Copy>(v: &mut [T], top: usize, size: usize, mut position: usize, x: T, less: &dyn Fn(&T, &T) -> bool) {
    let mut child = 2 * position + 2;
    while child < size {
        if less(&v[child], &v[child - 1]) {
            child -= 1;
        }
        v[position] = v[child];
        position = child;
        child = 2 * child + 2;
    }
    if child == size {
        v[position] = v[child - 1];
        position = child - 1;
    }
    while position > top {
        let parent = (position - 1) / 2;
        if !less(&v[parent], &x) {
            break;
        }
        v[position] = v[parent];
        position = parent;
    }
    v[position] = x;
}

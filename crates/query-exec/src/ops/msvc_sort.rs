const ISORT_MAX: usize = 32;

pub(crate) fn msvc_sort(a: &mut [usize], lt: &mut dyn FnMut(usize, usize) -> bool) {
    let n = a.len();
    sort_range(a, 0, n, n, lt);
}

fn get(a: &[usize], i: usize) -> usize {
    a.get(i).copied().unwrap_or(0)
}

fn set(a: &mut [usize], i: usize, v: usize) {
    if let Some(x) = a.get_mut(i) {
        *x = v;
    }
}

fn rotate_in(a: &mut [usize], h: usize, m: usize) {
    if let Some(s) = a.get_mut(h..=m) {
        s.rotate_right(1);
    }
}

fn sort_range(
    a: &mut [usize],
    mut f: usize,
    mut l: usize,
    mut ideal: usize,
    lt: &mut dyn FnMut(usize, usize) -> bool,
) {
    loop {
        if l - f <= ISORT_MAX {
            if l - f > 1 {
                insertion_sort(a, f, l, lt);
            }
            return;
        }
        if ideal == 0 {
            heap_sort(a, f, l, lt);
            return;
        }
        let (pf, pl) = partition(a, f, l, lt);
        ideal = (ideal >> 1) + (ideal >> 2);
        if pf - f < l - pl {
            sort_range(a, f, pf, ideal, lt);
            f = pl;
        } else {
            sort_range(a, pl, l, ideal, lt);
            l = pf;
        }
    }
}

fn med3(a: &mut [usize], f: usize, m: usize, l: usize, lt: &mut dyn FnMut(usize, usize) -> bool) {
    if lt(get(a, m), get(a, f)) {
        a.swap(m, f);
    }
    if lt(get(a, l), get(a, m)) {
        a.swap(l, m);
        if lt(get(a, m), get(a, f)) {
            a.swap(m, f);
        }
    }
}

fn guess_median(
    a: &mut [usize],
    f: usize,
    m: usize,
    l: usize,
    lt: &mut dyn FnMut(usize, usize) -> bool,
) {
    let c = l - f;
    if 40 < c {
        let s = (c + 1) >> 3;
        let t = s << 1;
        med3(a, f, f + s, f + t, lt);
        med3(a, m - s, m, m + s, lt);
        med3(a, l - t, l - s, l, lt);
        med3(a, f + s, m, l - s, lt);
    } else {
        med3(a, f, m, l, lt);
    }
}

fn partition(
    a: &mut [usize],
    f: usize,
    l: usize,
    lt: &mut dyn FnMut(usize, usize) -> bool,
) -> (usize, usize) {
    let m = f + ((l - f) >> 1);
    guess_median(a, f, m, l - 1, lt);
    let mut pf = m;
    let mut pl = pf + 1;
    while f < pf && !lt(get(a, pf - 1), get(a, pf)) && !lt(get(a, pf), get(a, pf - 1)) {
        pf -= 1;
    }
    while pl < l && !lt(get(a, pl), get(a, pf)) && !lt(get(a, pf), get(a, pl)) {
        pl += 1;
    }
    let mut gf = pl;
    let mut gl = pf;
    loop {
        while gf < l {
            if lt(get(a, pf), get(a, gf)) {
            } else if lt(get(a, gf), get(a, pf)) {
                break;
            } else if pl != gf {
                a.swap(pl, gf);
                pl += 1;
            } else {
                pl += 1;
            }
            gf += 1;
        }
        while f < gl {
            if lt(get(a, gl - 1), get(a, pf)) {
            } else if lt(get(a, pf), get(a, gl - 1)) {
                break;
            } else {
                pf -= 1;
                if pf != gl - 1 {
                    a.swap(pf, gl - 1);
                }
            }
            gl -= 1;
        }
        if gl == f && gf == l {
            return (pf, pl);
        }
        if gl == f {
            if pl != gf {
                a.swap(pf, pl);
            }
            pl += 1;
            a.swap(pf, gf);
            pf += 1;
            gf += 1;
        } else if gf == l {
            gl -= 1;
            pf -= 1;
            if gl != pf {
                a.swap(gl, pf);
            }
            pl -= 1;
            a.swap(pf, pl);
        } else {
            gl -= 1;
            a.swap(gf, gl);
            gf += 1;
        }
    }
}

fn insertion_sort(a: &mut [usize], f: usize, l: usize, lt: &mut dyn FnMut(usize, usize) -> bool) {
    for m in f + 1..l {
        let v = get(a, m);
        if lt(v, get(a, f)) {
            rotate_in(a, f, m);
        } else {
            let mut h = m;
            while lt(v, get(a, h - 1)) {
                h -= 1;
            }
            rotate_in(a, h, m);
        }
    }
}

fn heap_sort(a: &mut [usize], f: usize, l: usize, lt: &mut dyn FnMut(usize, usize) -> bool) {
    let Some(seg) = a.get_mut(f..l) else {
        return;
    };
    let mut n = seg.len();
    let mut h = n >> 1;
    while h > 0 {
        h -= 1;
        let v = get(seg, h);
        pop_heap_hole(seg, h, n, v, lt);
    }
    while n >= 2 {
        n -= 1;
        let v = get(seg, n);
        set(seg, n, get(seg, 0));
        pop_heap_hole(seg, 0, n, v, lt);
    }
}

fn pop_heap_hole(
    seg: &mut [usize],
    mut hole: usize,
    bottom: usize,
    val: usize,
    lt: &mut dyn FnMut(usize, usize) -> bool,
) {
    let top = hole;
    let mut idx = hole;
    let max_non_leaf = (bottom.saturating_sub(1)) >> 1;
    while idx < max_non_leaf {
        idx = 2 * idx + 2;
        if lt(get(seg, idx), get(seg, idx - 1)) {
            idx -= 1;
        }
        set(seg, hole, get(seg, idx));
        hole = idx;
    }
    if idx == max_non_leaf && bottom.is_multiple_of(2) {
        set(seg, hole, get(seg, bottom - 1));
        hole = bottom - 1;
    }
    while top < hole {
        let p = (hole - 1) >> 1;
        if !lt(get(seg, p), val) {
            break;
        }
        set(seg, hole, get(seg, p));
        hole = p;
    }
    set(seg, hole, val);
}

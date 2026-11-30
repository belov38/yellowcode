pub(crate) fn platform_order(names: &[&str]) -> Option<Vec<usize>> {
    if !names.iter().all(|name| {
        name.bytes()
            .all(|b| b.is_ascii() && !b.is_ascii_uppercase())
    }) {
        return None;
    }
    let keys: Vec<u32> = names.iter().map(|name| hash_nocase(name)).collect();
    let mut sorted: Vec<usize> = (0..names.len()).collect();
    sorted.sort_by(|&a, &b| names.get(a).cmp(&names.get(b)));
    let first = Container::filled(&keys, &sorted);
    Some(Container::filled(&keys, &first))
}

fn hash_nocase(name: &str) -> u32 {
    name.bytes().fold(0u32, |h, b| {
        h.wrapping_mul(37)
            .wrapping_add(u32::from(b.to_ascii_lowercase()))
    })
}

struct Container<'k> {
    keys: &'k [u32],
    next: Vec<usize>,
    prev: Vec<usize>,
    buckets: Vec<Option<(usize, usize)>>,
    size: usize,
}

impl<'k> Container<'k> {
    fn filled(keys: &'k [u32], order: &[usize]) -> Vec<usize> {
        let end = keys.len();
        let mut container = Container {
            keys,
            next: vec![end; end + 1],
            prev: vec![end; end + 1],
            buckets: vec![None; 8],
            size: 0,
        };
        for &node in order {
            container.insert(node);
        }
        container.iteration()
    }

    fn end(&self) -> usize {
        self.keys.len()
    }

    fn link_before(&mut self, at: usize, node: usize) {
        let before = self.prev.get(at).copied().unwrap_or(at);
        if let Some(slot) = self.next.get_mut(before) {
            *slot = node;
        }
        if let Some(slot) = self.prev.get_mut(node) {
            *slot = before;
        }
        if let Some(slot) = self.next.get_mut(node) {
            *slot = at;
        }
        if let Some(slot) = self.prev.get_mut(at) {
            *slot = node;
        }
    }

    fn unlink(&mut self, node: usize) {
        let (before, after) = (
            self.prev.get(node).copied().unwrap_or(node),
            self.next.get(node).copied().unwrap_or(node),
        );
        if let Some(slot) = self.next.get_mut(before) {
            *slot = after;
        }
        if let Some(slot) = self.prev.get_mut(after) {
            *slot = before;
        }
    }

    fn place(&mut self, node: usize) {
        let mask = self.buckets.len() - 1;
        let key = self.keys.get(node).copied().unwrap_or(0);
        let bucket = usize::try_from(key).unwrap_or(usize::MAX) & mask;
        let end = self.end();
        let Some(slot) = self.buckets.get(bucket).copied() else {
            return;
        };
        let (at, range) = match slot {
            None => (end, (node, node)),
            Some((lo, hi)) => (lo, (node, hi)),
        };
        self.link_before(at, node);
        if let Some(slot) = self.buckets.get_mut(bucket) {
            *slot = Some(range);
        }
    }

    fn insert(&mut self, node: usize) {
        self.place(node);
        self.size += 1;
        if load_exceeded(self.size, self.buckets.len()) {
            self.grow();
        }
    }

    fn grow(&mut self) {
        let buckets = self.buckets.len();
        let grown = if buckets < 512 {
            buckets * 8
        } else {
            buckets * 2
        };
        self.buckets = vec![None; grown];
        let end = self.end();
        for _ in 0..self.size {
            let first = self.next.get(end).copied().unwrap_or(end);
            self.unlink(first);
            self.place(first);
        }
    }

    fn iteration(&self) -> Vec<usize> {
        let end = self.end();
        let mut order = Vec::with_capacity(self.size);
        let mut node = self.next.get(end).copied().unwrap_or(end);
        for _ in 0..self.size {
            order.push(node);
            node = self.next.get(node).copied().unwrap_or(end);
        }
        order
    }
}

#[allow(clippy::cast_precision_loss)]
fn load_exceeded(size: usize, buckets: usize) -> bool {
    (size as f32) / (buckets as f32) > 1.0
}

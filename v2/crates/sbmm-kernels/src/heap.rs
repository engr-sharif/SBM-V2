//! The shared min-heap of `js/compute.js` — `heapNew` / `heapPush` /
//! `heapPop`, with its tie-break intact.
//!
//! The payload is the cell's NORTH-MAJOR index `nmi = (h-1-j)*w + i`, not the
//! storage index, so ties break "top-left first" and the §9 water goldens are
//! reproducible cell for cell. Keys are f64 because the JS array is a
//! `Float64Array` and a surveyed invert arrives as an f64.
//!
//! Moved from `wasm/sbmm-kernels` with its raw-pointer swaps replaced by
//! checked slice operations; the comparisons and the order of every swap are
//! unchanged, so the pop order is identical.

pub(crate) struct Heap {
    pub k: Vec<f64>,
    pub v: Vec<i32>,
    pub n: usize,
    pub top_key: f64,
}

impl Heap {
    pub fn new(cap: usize) -> Heap {
        let c = if cap < 64 { 64 } else { cap };
        Heap { k: vec![0.0; c], v: vec![0; c], n: 0, top_key: 0.0 }
    }

    #[inline]
    pub fn clear(&mut self) { self.n = 0; }

    #[inline]
    fn less(&self, a: usize, b: usize) -> bool {
        self.k[a] < self.k[b] || (self.k[a] == self.k[b] && self.v[a] < self.v[b])
    }

    #[inline]
    fn swap(&mut self, a: usize, b: usize) {
        self.k.swap(a, b);
        self.v.swap(a, b);
    }

    #[inline]
    pub fn push(&mut self, key: f64, val: i32) {
        if self.n == self.k.len() {
            let m = self.k.len() * 2;
            self.k.resize(m, 0.0);
            self.v.resize(m, 0);
        }
        let mut i = self.n;
        self.n += 1;
        self.k[i] = key;
        self.v[i] = val;
        while i > 0 {
            let p = (i - 1) >> 1;
            if self.less(i, p) { self.swap(p, i); i = p; } else { break; }
        }
    }

    /// Returns the payload; its key lands in `self.top_key`.
    #[inline]
    pub fn pop(&mut self) -> i32 {
        self.n -= 1;
        let n = self.n;
        let rv = self.v[0];
        self.top_key = self.k[0];
        if n > 0 {
            self.k[0] = self.k[n];
            self.v[0] = self.v[n];
            let mut i = 0usize;
            loop {
                let l = i * 2 + 1;
                let r = l + 1;
                let mut m = i;
                if l < n && self.less(l, m) { m = l; }
                if r < n && self.less(r, m) { m = r; }
                if m == i { break; }
                self.swap(m, i);
                i = m;
            }
        }
        rv
    }
}

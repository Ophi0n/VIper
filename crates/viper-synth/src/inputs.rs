//! Inputs to discriminate candidates by: special values of each type first, then seeded
//! random ones. Deterministic for a seed.

use crate::ty::Ty;
use crate::verify::special;

/// SplitMix64.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    pub fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }

    /// A value of `ty`: a special one, a small integer or random bits, a third each.
    pub fn value(&mut self, ty: Ty) -> u64 {
        let special = special(ty);
        match self.below(3) {
            0 => special[self.below(special.len())],
            1 if ty.is_int() => (self.next_u64() % 64) & ty.mask(),
            _ => self.next_u64() & ty.mask(),
        }
    }
}

/// About `count` input tuples of types `tys`: every tuple of the first special values of
/// each type, as many of them as fit in half the count, then random tuples.
pub fn seeds(tys: &[Ty], count: usize, rng: &mut Rng) -> Vec<Vec<u64>> {
    let lists: Vec<Vec<u64>> = tys.iter().map(|&t| special(t)).collect();
    let mut k = lists.iter().map(Vec::len).max().unwrap_or(0);
    while k > 1 && k.pow(tys.len() as u32) > count / 2 {
        k -= 1;
    }
    let mut out: Vec<Vec<u64>> = vec![Vec::new()];
    for list in &lists {
        let head = &list[..k.min(list.len())];
        out = out
            .iter()
            .flat_map(|row| head.iter().map(move |&x| [row.as_slice(), &[x]].concat()))
            .collect();
    }
    while out.len() < count {
        out.push(tys.iter().map(|&t| rng.value(t)).collect());
    }
    out.sort();
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeds_start_with_special_values_and_are_deterministic() {
        let a = seeds(&[Ty::F32, Ty::F32], 100, &mut Rng::new(7));
        let b = seeds(&[Ty::F32, Ty::F32], 100, &mut Rng::new(7));
        assert_eq!(a, b);
        assert!(a.len() >= 90 && a.len() <= 100, "{}", a.len());
        assert!(a.contains(&vec![0, 0x8000_0000]));
        let one = seeds(&[Ty::I32], 40, &mut Rng::new(1));
        assert!(one.contains(&vec![0xFFFF_FFFF]) && one.iter().all(|r| r.len() == 1));
    }
}

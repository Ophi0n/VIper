//! From a spec to what runs: the variants (the product of the axes), the order of each
//! round (shuffled by a recorded seed, the reference kernel in every round) and the size
//! of a block of samples (one command list, well under the TDR limit).

use crate::lab::json::Json;
use crate::lab::spec::{Params, Spec};

/// SplitMix64: small, seeded, the same on every machine.
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed)
    }

    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number below `n` (not zero).
    pub fn below(&mut self, n: u64) -> u64 {
        ((u128::from(self.next()) * u128::from(n)) >> 64) as u64
    }

    /// A number in [0, 1).
    pub fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    pub fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            let j = self.below(i as u64 + 1) as usize;
            items.swap(i, j);
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Variant {
    pub index: usize,
    pub name: String,
    /// The name without the work axis: the variants a fit is made over.
    pub series: String,
    pub params: Params,
    pub work: Option<f64>,
}

fn label(pairs: &[(String, Json)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{k}={}", v.label()))
        .collect::<Vec<_>>()
        .join(",")
}

fn join(head: &str, tail: &str) -> String {
    match (head.is_empty(), tail.is_empty()) {
        (true, _) => tail.to_owned(),
        (_, true) => head.to_owned(),
        _ => format!("{head}/{tail}"),
    }
}

/// Every combination of `axes`, in order, the last axis changing fastest.
fn product(axes: &[(String, Vec<Json>)]) -> Vec<Vec<(String, Json)>> {
    axes.iter().fold(vec![Vec::new()], |done, (key, values)| {
        done.iter()
            .flat_map(|head| {
                values.iter().map(move |v| {
                    let mut next = head.clone();
                    next.push((key.clone(), v.clone()));
                    next
                })
            })
            .collect()
    })
}

fn skipped(skip: &[Params], params: &Params) -> bool {
    skip.iter()
        .any(|s| s.iter().all(|(k, v)| params.get(k) == Some(v)))
}

/// The variants of `spec`: each explicit variant (or one without a name) under every
/// combination of the axes, then of the work values; those a `skip` entry matches left
/// out.
pub fn variants(spec: &Spec) -> Vec<Variant> {
    let explicit = if spec.variants.is_empty() {
        vec![(String::new(), Params::new())]
    } else {
        spec.variants.clone()
    };
    let work: Vec<Option<Json>> = match &spec.work {
        Some(w) => w.values.iter().cloned().map(Some).collect(),
        None => vec![None],
    };
    let mut all = Vec::new();
    for (name, own) in &explicit {
        for combination in product(&spec.axes) {
            let series = join(name, &label(&combination));
            for value in &work {
                let mut params = spec.fixed.clone();
                params.extend(own.clone());
                params.extend(combination.iter().cloned());
                params.extend(spec.overrides.clone());
                let (full, work) = match (value, &spec.work) {
                    (Some(v), Some(w)) => {
                        params.insert(w.axis.clone(), v.clone());
                        (
                            join(&series, &label(&[(w.axis.clone(), v.clone())])),
                            v.as_f64(),
                        )
                    }
                    _ => (series.clone(), None),
                };
                if skipped(&spec.skip, &params) {
                    continue;
                }
                all.push(Variant {
                    index: all.len(),
                    name: if full.is_empty() {
                        spec.workload.clone()
                    } else {
                        full
                    },
                    series: series.clone(),
                    params,
                    work,
                });
            }
        }
    }
    all
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Item {
    Reference,
    Variant(usize),
}

/// The order of round `round`: the variants still running and the reference kernel,
/// shuffled by a generator seeded from the spec's seed, the repetition and the round.
pub fn round(seed: u64, repetition: u32, round: u32, active: &[usize]) -> Vec<Item> {
    let mut items: Vec<Item> = std::iter::once(Item::Reference)
        .chain(active.iter().map(|&v| Item::Variant(v)))
        .collect();
    let mut rng = Rng::new(seed ^ (u64::from(repetition) << 32) ^ u64::from(round));
    rng.shuffle(&mut items);
    items
}

/// Samples to a command list: as many as fit in `budget_ms` at `estimate_ns` each, at
/// least one and at most `most`.
pub fn block(estimate_ns: f64, budget_ms: f64, most: u32) -> u32 {
    if estimate_ns.is_nan() || estimate_ns <= 0.0 {
        return 1;
    }
    let fit = (budget_ms * 1e6 / estimate_ns).floor();
    (fit.min(f64::from(most)) as u32).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(text: &str) -> Spec {
        Spec::parse(text).expect("a spec")
    }

    #[test]
    fn the_variants_are_the_product_of_the_axes_less_the_skipped() {
        let s = spec(
            r#"{"workload": "valu", "fixed": {"unroll": 8},
                "axes": {"op": ["fma", "rcp"], "chains": [1, 8]},
                "work": {"axis": "iterations", "values": [256, 512]},
                "skip": [{"op": "rcp", "chains": 8}]}"#,
        );
        let all = variants(&s);
        assert_eq!(all.len(), 2 * 2 * 2 - 2);
        assert_eq!(all[0].name, "chains=1,op=fma/iterations=256");
        assert_eq!(all[0].series, "chains=1,op=fma");
        assert_eq!(all[1].work, Some(512.0));
        assert_eq!(all[0].params.get("unroll"), Some(&Json::Num(8.0)));
        assert!(
            all.iter()
                .all(|v| !(v.name.contains("op=rcp") && v.name.contains("chains=8")))
        );
        assert!(all.iter().enumerate().all(|(n, v)| v.index == n));
    }

    #[test]
    fn explicit_variants_are_crossed_with_the_axes() {
        let s = spec(
            r#"{"workload": "forms",
                "variants": [{"name": "minabs", "params": {"form": "minabs"}},
                             {"name": "fast", "params": {"form": "plain", "precise": false}}],
                "axes": {"chains": [1, 8]}}"#,
        );
        let names: Vec<String> = variants(&s).into_iter().map(|v| v.name).collect();
        assert_eq!(
            names,
            [
                "minabs/chains=1",
                "minabs/chains=8",
                "fast/chains=1",
                "fast/chains=8"
            ]
        );
        let bare = spec(r#"{"workload": "empty"}"#);
        assert_eq!(variants(&bare)[0].name, "empty");
    }

    #[test]
    fn the_rounds_are_the_same_for_the_same_seed() {
        let active = [0, 1, 2, 3, 4, 5, 6, 7];
        let a = round(1, 0, 3, &active);
        assert_eq!(a, round(1, 0, 3, &active));
        assert_ne!(a, round(2, 0, 3, &active));
        assert_ne!(a, round(1, 0, 4, &active));
        assert_ne!(a, round(1, 1, 3, &active));
        let mut sorted = a.clone();
        sorted.sort();
        let expected: Vec<Item> = std::iter::once(Item::Reference)
            .chain(active.iter().map(|&v| Item::Variant(v)))
            .collect();
        assert_eq!(sorted, expected);
    }

    #[test]
    fn every_place_is_taken_by_every_item_over_many_rounds() {
        let active = [0, 1, 2];
        let mut firsts = [0; 4];
        for r in 0..400 {
            match round(5, 0, r, &active)[0] {
                Item::Reference => firsts[0] += 1,
                Item::Variant(v) => firsts[v + 1] += 1,
            }
        }
        assert!(firsts.iter().all(|&n| n > 60), "{firsts:?}");
    }

    #[test]
    fn a_block_fits_its_budget() {
        assert_eq!(block(1e6, 50.0, 64), 50);
        assert_eq!(block(10.0, 50.0, 64), 64);
        assert_eq!(block(3e9, 50.0, 64), 1);
        assert_eq!(block(0.0, 50.0, 64), 1);
        assert_eq!(block(f64::NAN, 50.0, 64), 1);
    }

    #[test]
    fn the_generator_is_seeded_and_uniform_enough() {
        let (mut a, mut b) = (Rng::new(42), Rng::new(42));
        assert_eq!(a.next(), b.next());
        let mut counts = [0; 8];
        for _ in 0..8000 {
            counts[Rng::below(&mut a, 8) as usize] += 1;
        }
        assert!(
            counts.iter().all(|&c| (850..1150).contains(&c)),
            "{counts:?}"
        );
        let mut items: Vec<u32> = (0..50).collect();
        a.shuffle(&mut items);
        let mut sorted = items.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, (0..50).collect::<Vec<_>>());
        assert_ne!(items, sorted);
    }
}

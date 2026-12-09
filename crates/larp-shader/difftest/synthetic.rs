//! A module written by hand that holds what each clean-up pass looks for,
//! where the translations of the small fixtures do not: constants meeting
//! constants and a branch on one, a condition used again behind its
//! branch, a float product written both ways round, reads of a place
//! around a store to it, the same first-lane read where different lanes
//! run, and a loop with a value that does not change in it beside a read
//! that does. [`passes_keep_what_it_stores`] holds every set of passes to
//! what the module stores without them.
//!
//! `dx.op` declarations carry the attributes the lowering gives them: the
//! passes tell what a call does by them (`opt::effect`).

use std::collections::HashMap;

use super::super::bitcode::interp::Host;
use super::super::bitcode::{Attr, Bin, Cast, Module, Term, Ty, V, opt, pred};
use super::{PASS_SETS, SPECIAL, bytes, next};

const THREADS: u32 = 64;
/// Dword columns of the output buffer, a dword a thread each.
const COLUMNS: u32 = 13;

/// The module and the types its calls need.
struct Made {
    m: Module,
    i32t: Ty,
    handle: Ty,
    /// The thread, and the handles of the output and input buffers.
    tid: V,
    out: V,
    input: V,
}

impl Made {
    fn op(&mut self, block: usize, name: &str, attr: Attr, ret: Ty, args: Vec<V>) -> V {
        let params = args.iter().map(|&a| self.m.type_of(a)).collect();
        let ty = self.m.func_ty(ret, params);
        let f = self.m.function(&format!("dx.op.{name}"), ty, Some(attr), false);
        self.m.call(block, f, args)
    }

    fn heap(&mut self, block: usize, slot: u32) -> V {
        let (code, slot, no) = (self.m.i32(218), self.m.i32(slot), self.m.bool(false));
        self.op(block, "createHandleFromHeap", Attr::ReadNone, self.handle, vec![code, slot, no, no])
    }

    fn load(&mut self, block: usize, handle: V, at: V) -> V {
        let res = self.m.named_struct("dx.types.ResRet.i32", vec![self.i32t; 5]);
        let (code, undef, mask, align) = (self.m.i32(139), self.m.undef(self.i32t), self.m.i8(1), self.m.i32(4));
        let r = self.op(block, "rawBufferLoad.i32", Attr::ReadOnly, res, vec![code, handle, at, undef, mask, align]);
        self.m.extract(block, r, 0)
    }

    /// The byte offset of this thread's dword of `column`.
    fn at(&mut self, block: usize, column: u32) -> V {
        let (base, two) = (self.m.i32(column * THREADS), self.m.i32(2));
        let dword = self.m.bin(block, Bin::Add, self.tid, base);
        self.m.bin(block, Bin::Shl, dword, two)
    }

    /// Stores `v` to this thread's dword of `column` of the output.
    fn store(&mut self, block: usize, column: u32, v: V) {
        let at = self.at(block, column);
        let (void, code, undef, mask, align) = (self.m.void(), self.m.i32(140), self.m.undef(self.i32t), self.m.i8(1), self.m.i32(4));
        self.op(block, "rawBufferStore.i32", Attr::NoUnwind, void, vec![code, self.out, at, undef, v, undef, undef, undef, mask, align]);
    }

    fn first_lane(&mut self, block: usize, v: V) -> V {
        let code = self.m.i32(118);
        self.op(block, "waveReadLaneFirst.i32", Attr::NoUnwind, self.i32t, vec![code, v])
    }
}

fn module() -> Module {
    let mut m = Module::default();
    let (i32t, i8t, f32t) = (m.int(32), m.int(8), m.float());
    let pointer = m.ptr(i8t);
    let handle = m.named_struct("dx.types.Handle", vec![pointer]);
    let [b0, dead, live, yes, no, join, head, body, end] = std::array::from_fn(|_| m.new_block());
    let mut s = Made { m, i32t, handle, tid: V::Const(0), out: V::Const(0), input: V::Const(0) };
    let (code, x) = (s.m.i32(95), s.m.i32(0));
    s.tid = s.op(b0, "threadIdInGroup.i32", Attr::ReadNone, i32t, vec![code, x]);
    s.out = s.heap(b0, 0);
    s.input = s.heap(b0, 1);
    let k = |s: &mut Made, v: u32| s.m.i32(v);
    let bin = |s: &mut Made, block, op, a, b| s.m.bin(block, op, a, b);
    // a and b: this thread's two dwords of the input.
    let three = k(&mut s, 3);
    let tid = s.tid;
    let at = bin(&mut s, b0, Bin::Shl, tid, three);
    let a = s.load(b0, s.input, at);
    let four = k(&mut s, 4);
    let at = bin(&mut s, b0, Bin::Add, at, four);
    let b = s.load(b0, s.input, at);

    // Constants and identities, and a branch on a constant (FOLD).
    let (five, minus8, ones, one, zero) = (k(&mut s, 5), k(&mut s, -8i32 as u32), k(&mut s, u32::MAX), k(&mut s, 1), k(&mut s, 0));
    let forty = bin(&mut s, b0, Bin::Shl, five, three);
    let same = bin(&mut s, b0, Bin::And, a, ones);
    let logical = bin(&mut s, b0, Bin::LShr, minus8, one);
    let arithmetic = bin(&mut s, b0, Bin::AShr, minus8, one);
    let (f2, f4) = (s.m.f32(2.0f32.to_bits()), s.m.f32(4.0f32.to_bits()));
    let less = s.m.cmp(b0, pred::OLT, f2, f4);
    let not_less = s.m.cmp(b0, pred::OGE, f2, f4);
    let negative = s.m.cmp(b0, pred::SLT, ones, zero);
    let picks = [s.m.select(b0, less, a, b), s.m.select(b0, not_less, a, b), s.m.select(b0, negative, b, a)];
    let mut fold = bin(&mut s, b0, Bin::Add, forty, same);
    for (v, op) in [logical, arithmetic].into_iter().chain(picks).zip([Bin::Xor, Bin::Add, Bin::Xor, Bin::Add, Bin::Sub]) {
        fold = bin(&mut s, b0, op, fold, v);
    }
    s.m.terminate(b0, Term::CondBr(not_less, dead, live));
    s.store(dead, 12, one);
    s.m.terminate(dead, Term::Br(live));
    let way = s.m.phi(live, i32t);
    s.m.set_phi(way, vec![(five, b0), (three, dead)]);
    let fold = bin(&mut s, live, Bin::Mul, fold, way);
    s.store(live, 0, fold);

    // A float product written both ways round: two values where both factors are
    // NaNs (REUSE keeps float operations as written).
    let (fa, fb) = (s.m.cast(live, Cast::Bitcast, a, f32t), s.m.cast(live, Cast::Bitcast, b, f32t));
    for (column, (x, y)) in [(1, (fa, fb)), (2, (fb, fa))] {
        let product = bin(&mut s, live, Bin::Mul, x, y);
        let bits = s.m.cast(live, Cast::Bitcast, product, i32t);
        s.store(live, column, bits);
    }

    // Reads of a place before and after a store to it (LOADS, FIXED).
    let place = s.at(live, 7);
    let before = s.load(live, s.out, place);
    s.store(live, 7, a);
    let after = s.load(live, s.out, place);
    s.store(live, 3, before);
    s.store(live, 4, after);

    // A condition used again behind its branch, with its opposite (FACTS); and the
    // same first-lane read by every lane, by each side's lanes, and by every lane
    // again (REUSE and LOADS leave wave operations to the lanes that run them).
    let first_of_all = s.first_lane(live, a);
    let under = s.m.cmp(live, pred::IULT, a, b);
    s.m.terminate(live, Term::CondBr(under, yes, no));
    let mut sides = Vec::new();
    for side in [yes, no] {
        let pick = s.m.select(side, under, a, b);
        let opposite = s.m.cmp(side, pred::IUGE, a, b);
        let opposite = s.m.cast(side, Cast::ZExt, opposite, i32t);
        let both = bin(&mut s, side, Bin::Add, pick, opposite);
        sides.push((both, s.first_lane(side, a)));
        s.m.terminate(side, Term::Br(join));
    }
    let (both, first_of_side) = (s.m.phi(join, i32t), s.m.phi(join, i32t));
    s.m.set_phi(both, vec![(sides[0].0, yes), (sides[1].0, no)]);
    s.m.set_phi(first_of_side, vec![(sides[0].1, yes), (sides[1].1, no)]);
    let first_again = s.first_lane(join, a);
    for (column, v) in [(5, both), (6, first_of_side), (8, first_of_all), (9, first_again)] {
        s.store(join, column, v);
    }
    s.m.terminate(join, Term::Br(head));

    // A loop of `b & 3` rounds: a product that is the same every round beside a
    // read of the place the loop stores to (FIXED moves the first out, not the second).
    let (i, sum) = (s.m.phi(head, i32t), s.m.phi(head, i32t));
    let tripled = bin(&mut s, head, Bin::Mul, a, three);
    let place = s.at(head, 10);
    let seen = s.load(head, s.out, place);
    let trips = bin(&mut s, head, Bin::And, b, three);
    let go = s.m.cmp(head, pred::IULT, i, trips);
    s.m.terminate(head, Term::CondBr(go, body, end));
    let sum1 = bin(&mut s, body, Bin::Add, sum, tripled);
    let sum1 = bin(&mut s, body, Bin::Add, sum1, seen);
    s.store(body, 10, sum1);
    let i1 = bin(&mut s, body, Bin::Add, i, one);
    s.m.terminate(body, Term::Br(head));
    s.m.set_phi(i, vec![(zero, join), (i1, body)]);
    s.m.set_phi(sum, vec![(zero, join), (sum1, body)]);
    s.store(end, 11, sum);
    s.m.terminate(end, Term::Ret);
    s.m
}

/// What the module stores, for `input` (two dwords a thread), on waves of `wave` lanes.
fn run(m: &Module, input: &[u32], wave: usize) -> Vec<u8> {
    let output: Vec<u32> = (0..COLUMNS * THREADS).map(|n| n.wrapping_mul(0x0101_0101)).collect();
    let mut host = Host { wave, threads: THREADS, order: Vec::new(), group: 0, bound: HashMap::new(), heap: HashMap::from([(0, 0), (1, 1)]), buffers: vec![bytes(&output), bytes(input)] };
    m.run(&mut host);
    host.buffers.swap_remove(0)
}

#[test]
fn passes_keep_what_it_stores() {
    let mut seed = 0x2545_F491;
    let pairs = SPECIAL.len() * SPECIAL.len();
    // Every pair of special values, then pseudo-random dwords.
    let inputs: Vec<Vec<u32>> = (0..pairs / THREADS as usize + 8)
        .map(|round| {
            let mut pair = |n: usize| if n < pairs { [SPECIAL[n / SPECIAL.len()], SPECIAL[n % SPECIAL.len()]] } else { [next(&mut seed), next(&mut seed)] };
            (0..THREADS as usize).flat_map(|lane| pair(round * THREADS as usize + lane)).collect()
        })
        .collect();
    let plain = module();
    for passes in PASS_SETS {
        let mut cleaned = module();
        cleaned.optimise(passes);
        assert!(passes != opt::MODULE || cleaned.size() < plain.size(), "the passes left the module as it was");
        for (round, input) in inputs.iter().enumerate() {
            for wave in [1, 32, 64] {
                let (got, want) = (run(&cleaned, input, wave), run(&plain, input, wave));
                if let Some(at) = (0..got.len() / 4).find(|&at| got[4 * at..4 * at + 4] != want[4 * at..4 * at + 4]) {
                    let dword = |b: &[u8]| u32::from_le_bytes(b[4 * at..4 * at + 4].try_into().expect("a dword"));
                    let thread = at % THREADS as usize;
                    panic!(
                        "after passes {passes:#x} (dispatch {round}, waves of {wave}): thread {thread} stores {:#010x} in column {}, not {:#010x}; a = {:#010x}, b = {:#010x}",
                        dword(&got),
                        at / THREADS as usize,
                        dword(&want),
                        input[2 * thread],
                        input[2 * thread + 1]
                    );
                }
            }
        }
    }
}

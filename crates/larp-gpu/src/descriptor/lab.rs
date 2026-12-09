//! The descriptor host's lookups one at a time, for the benches (`benches/descriptor.rs`,
//! the `lab` feature): records laid out as the title's, the reads of them, the views
//! table, and a host sampler heap made from them, on the host device.

use super::host::HostHeap;
use super::{VIEW_TAG, View, read_record, staged_record, view_at, words_for, writing};

/// Records of samplers, 32 bytes each as in the title's heaps, each naming its own entry
/// of the views table.
pub struct Records(Box<[Record]>);

#[repr(C, align(32))]
struct Record([u32; 8]);

/// A host sampler description (`D3D12_SAMPLER_DESC`, 13 words): linear, wrapping, no
/// comparison, its last level `k` so that each sampler is an entry of its own.
fn sampler(k: u32) -> [u32; 13] {
    [0x15, 1, 1, 1, 0, 1, 1, 0, 0, 0, 0, 0, (k as f32).to_bits()]
}

impl Records {
    /// `n` samplers, entered in the views table.
    pub fn new(n: u32) -> Records {
        Records(
            (0..n)
                .map(|k| {
                    let [i, generation] = words_for(View::Sampler(sampler(k)));
                    Record([VIEW_TAG, i, generation, 0, 0, 0, 0, 0])
                })
                .collect(),
        )
    }

    pub fn len(&self) -> u32 {
        self.0.len() as u32
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn handle(&self, k: u32) -> u64 {
        &self.0[k as usize] as *const Record as u64
    }

    /// The tag, index and generation of record `k`, under its stripe's sequence lock
    /// (`read_record`, as a sampler's look reads them).
    pub fn read(&self, k: u32) -> [u32; 3] {
        read_record::<3>(self.handle(k))
    }

    /// The whole of record `k`, as a table entry's lookup reads it (`staged_record`): its
    /// index, or none.
    pub fn staged(&self, k: u32) -> Option<u32> {
        staged_record(self.handle(k)).map(|r| r.i)
    }

    /// The view record `k` names, copied under the views table's lock (`view_at`).
    pub fn view(&self, k: u32) -> bool {
        let [_, i, generation] = self.read(k);
        view_at(i, generation).is_some()
    }

    /// A write of record `k` as the title's are counted (`writing`): readers of its
    /// stripe read again meanwhile. The words stay as they are.
    pub fn write(&self, k: u32) {
        drop(writing(self.handle(k)));
    }
}

/// A host sampler heap whose every slot was made from its record (`HostHeap::mirror`
/// at the title's write), as a draw finds them.
pub struct Samplers {
    heap: HostHeap,
    pub records: Records,
}

impl Samplers {
    /// `None` without a host device.
    pub fn new(n: u32) -> Option<Samplers> {
        let s = Samplers { heap: HostHeap::new(true, n)?, records: Records::new(n) };
        for k in 0..n {
            s.heap.mirror(k, s.records.handle(k), false);
        }
        assert!((0..n).all(|k| s.stands(k)), "a sampler slot made from its record does not stand");
        Some(s)
    }

    /// A draw's look at slot `k` without a lock: whether it stands (`sampler_stands`).
    pub fn stands(&self, k: u32) -> bool {
        self.heap.sampler_stands(k, self.records.handle(k))
    }

    /// A draw's look at slot `k` under the locks (`mirror` for a draw: `make_from`),
    /// which finds it made and changes nothing.
    pub fn mirror(&self, k: u32) -> bool {
        self.heap.mirror(k, self.records.handle(k), true).is_some()
    }

    /// A draw's look as `LARP_OPT_SAMPLER_STANDS` has it: the locks only where the slot
    /// does not stand.
    pub fn look(&self, k: u32) -> bool {
        self.stands(k) || self.mirror(k)
    }
}

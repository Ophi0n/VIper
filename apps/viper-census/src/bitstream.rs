//! The LLVM bitstream container format: blocks of records, with the
//! abbreviations a writer may define for them (LLVM's `BitstreamReader`).
//!
//! ```text
//! "BC" 0xC0 0xDE, then at abbreviation width 2:
//! id 0 END_BLOCK       align to 32 bits
//! id 1 ENTER_SUBBLOCK  block id vbr8, new width vbr4, align, length u32 (words)
//! id 2 DEFINE_ABBREV   count vbr5, then per operand: literal? fixed1,
//!                      literal: value vbr8; else encoding fixed3
//!                      (1 fixed, 2 vbr, 3 array, 4 char6, 5 blob),
//!                      fixed and vbr: width vbr5
//! id 3 UNABBREV_RECORD code vbr6, count vbr6, operands vbr6
//! id 4+ a record laid out by the block's abbreviation id - 4
//! ```
//!
//! Block 0 (`BLOCKINFO`) holds abbreviations for the blocks its `SETBID`
//! records name. Everything is read strictly: what the format does not
//! allow is an error, never skipped.

use std::collections::HashMap;
use std::fmt;

const MAGIC: [u8; 4] = [0x42, 0x43, 0xC0, 0xDE];
const END_BLOCK: u64 = 0;
const ENTER_SUBBLOCK: u64 = 1;
const DEFINE_ABBREV: u64 = 2;
const UNABBREV_RECORD: u64 = 3;
const BLOCKINFO: u64 = 0;
const SETBID: u64 = 1;
/// LLVM modules nest four deep (module, function, constants); more is not bitcode.
const MAX_DEPTH: usize = 8;
const CHAR6: &[u8; 64] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789._";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    /// Where in the stream, in bits.
    pub bit: usize,
    pub what: &'static str,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "bitstream at bit {}: {}", self.bit, self.what)
    }
}

impl std::error::Error for Error {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub code: u64,
    /// The operands; a blob's bytes follow the others, one each.
    pub ops: Vec<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    Record(Record),
    Block(Block),
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Block {
    pub id: u64,
    /// Records and blocks in stream order.
    pub items: Vec<Item>,
}

impl Block {
    pub fn records(&self) -> impl Iterator<Item = &Record> {
        self.items.iter().filter_map(|i| match i {
            Item::Record(r) => Some(r),
            Item::Block(_) => None,
        })
    }

    pub fn blocks(&self, id: u64) -> impl Iterator<Item = &Block> {
        self.items.iter().filter_map(move |i| match i {
            Item::Block(b) if b.id == id => Some(b),
            _ => None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Operand {
    Literal(u64),
    Fixed(u32),
    Vbr(u32),
    Array,
    Char6,
    Blob,
}

type Abbrev = Vec<Operand>;

struct Reader<'a> {
    data: &'a [u8],
    bit: usize,
    /// Abbreviations `BLOCKINFO` gave each block id.
    info: HashMap<u64, Vec<Abbrev>>,
}

/// The top-level blocks of a bitcode stream, `BLOCKINFO` applied and left out.
pub fn parse(bitcode: &[u8]) -> Result<Vec<Block>, Error> {
    let mut r = Reader {
        data: bitcode,
        bit: 32,
        info: HashMap::new(),
    };
    if bitcode.get(..4) != Some(&MAGIC) {
        return Err(Error {
            bit: 0,
            what: "no LLVM bitcode magic",
        });
    }
    if !bitcode.len().is_multiple_of(4) {
        return Err(Error {
            bit: 0,
            what: "length is not a multiple of 32 bits",
        });
    }
    let mut out = Vec::new();
    while r.bit < r.data.len() * 8 {
        if r.fixed(2)? != ENTER_SUBBLOCK {
            return r.fail("a top-level entry that is not a block");
        }
        if let Some(block) = r.block(0)? {
            out.push(block);
        }
    }
    Ok(out)
}

impl Reader<'_> {
    fn fail<T>(&self, what: &'static str) -> Result<T, Error> {
        Err(Error {
            bit: self.bit,
            what,
        })
    }

    fn fixed(&mut self, width: u32) -> Result<u64, Error> {
        if width > 64 {
            return self.fail("a field wider than 64 bits");
        }
        let end = self.bit + width as usize;
        if end > self.data.len() * 8 {
            return self.fail("read past the end");
        }
        let mut value = 0u64;
        let mut got = 0;
        while got < width {
            let byte = self.data[self.bit / 8];
            let shift = (self.bit % 8) as u32;
            let take = (8 - shift).min(width - got);
            let bits = u64::from(byte >> shift) & ((1u64 << take) - 1);
            value |= bits << got;
            got += take;
            self.bit += take as usize;
        }
        Ok(value)
    }

    fn vbr(&mut self, width: u32) -> Result<u64, Error> {
        if !(1..=32).contains(&width) {
            return self.fail("a variable-width field of width 0 or over 32");
        }
        let high = 1u64 << (width - 1);
        let mut value = 0u64;
        let mut shift = 0u32;
        loop {
            let chunk = self.fixed(width)?;
            if shift >= 64 {
                return self.fail("a variable-width value over 64 bits");
            }
            value |= (chunk & (high - 1)) << shift;
            if chunk & high == 0 {
                return Ok(value);
            }
            shift += width - 1;
        }
    }

    fn align(&mut self) {
        self.bit = self.bit.next_multiple_of(32);
    }

    /// A block from after its `ENTER_SUBBLOCK` id; `None` for `BLOCKINFO`.
    fn block(&mut self, depth: usize) -> Result<Option<Block>, Error> {
        if depth >= MAX_DEPTH {
            return self.fail("blocks nested too deep");
        }
        let id = self.vbr(8)?;
        let width = self.vbr(4)? as u32;
        self.align();
        let words = self.fixed(32)? as usize;
        let end = self.bit + words * 32;
        if width < 2 || end > self.data.len() * 8 {
            return self.fail("a block header with a bad width or length");
        }
        let mut abbrevs = self.info.get(&id).cloned().unwrap_or_default();
        let mut block = Block {
            id,
            items: Vec::new(),
        };
        // BLOCKINFO: the block id its abbreviations are for.
        let mut target = None;
        loop {
            if self.bit >= end {
                return self.fail("a block without its end");
            }
            match self.fixed(width)? {
                END_BLOCK => {
                    self.align();
                    if self.bit != end {
                        return self.fail("a block that ends off its length");
                    }
                    return Ok((id != BLOCKINFO).then_some(block));
                }
                ENTER_SUBBLOCK => {
                    if let Some(inner) = self.block(depth + 1)? {
                        block.items.push(Item::Block(inner));
                    }
                }
                DEFINE_ABBREV => {
                    let abbrev = self.define()?;
                    if id != BLOCKINFO {
                        abbrevs.push(abbrev);
                    } else if let Some(target) = target {
                        self.info.entry(target).or_default().push(abbrev);
                    } else {
                        return self.fail("an abbreviation in BLOCKINFO before SETBID");
                    }
                }
                UNABBREV_RECORD => {
                    let code = self.vbr(6)?;
                    let count = self.vbr(6)?;
                    self.plausible(count)?;
                    let ops = (0..count).map(|_| self.vbr(6)).collect::<Result<_, _>>()?;
                    let record = Record { code, ops };
                    if id == BLOCKINFO && record.code == SETBID {
                        target = record.ops.first().copied();
                    }
                    block.items.push(Item::Record(record));
                }
                n => {
                    let Some(abbrev) = abbrevs.get((n - 4) as usize) else {
                        return self.fail("an abbreviation id nothing defined");
                    };
                    let abbrev = abbrev.clone();
                    block.items.push(Item::Record(self.abbreviated(&abbrev)?));
                }
            }
        }
    }

    fn define(&mut self) -> Result<Abbrev, Error> {
        let count = self.vbr(5)?;
        let mut ops = Vec::new();
        for _ in 0..count {
            if self.fixed(1)? == 1 {
                ops.push(Operand::Literal(self.vbr(8)?));
                continue;
            }
            ops.push(match self.fixed(3)? {
                1 => Operand::Fixed(self.vbr(5)? as u32),
                2 => Operand::Vbr(self.vbr(5)? as u32),
                3 => Operand::Array,
                4 => Operand::Char6,
                5 => Operand::Blob,
                _ => return self.fail("an unknown abbreviation encoding"),
            });
        }
        // An array takes the operand after it as its element and ends the
        // abbreviation; a blob ends it too.
        let last = ops.len().saturating_sub(1);
        let misplaced = ops.iter().enumerate().any(|(i, op)| match op {
            Operand::Array => i + 2 != ops.len(),
            Operand::Blob => i != last,
            _ => false,
        });
        if ops.is_empty() || misplaced {
            return self.fail("a malformed abbreviation");
        }
        Ok(ops)
    }

    fn scalar(&mut self, op: Operand) -> Result<u64, Error> {
        match op {
            Operand::Literal(v) => Ok(v),
            Operand::Fixed(w) => self.fixed(w),
            Operand::Vbr(w) => self.vbr(w),
            Operand::Char6 => Ok(u64::from(CHAR6[self.fixed(6)? as usize])),
            Operand::Array | Operand::Blob => self.fail("an array of arrays or blobs"),
        }
    }

    /// A count the rest of the stream cannot hold is not one.
    fn plausible(&self, count: u64) -> Result<(), Error> {
        if count > (self.data.len() * 8 - self.bit) as u64 {
            return self.fail("a count past the end");
        }
        Ok(())
    }

    fn abbreviated(&mut self, abbrev: &[Operand]) -> Result<Record, Error> {
        let mut values = Vec::new();
        let mut i = 0;
        while i < abbrev.len() {
            match abbrev[i] {
                Operand::Array => {
                    let count = self.vbr(6)?;
                    self.plausible(count)?;
                    for _ in 0..count {
                        values.push(self.scalar(abbrev[i + 1])?);
                    }
                    i += 1;
                }
                Operand::Blob => {
                    let count = self.vbr(6)? as usize;
                    self.align();
                    let start = self.bit / 8;
                    let Some(bytes) = self.data.get(start..start.saturating_add(count)) else {
                        return self.fail("a blob past the end");
                    };
                    values.extend(bytes.iter().map(|&b| u64::from(b)));
                    self.bit += count * 8;
                    self.align();
                }
                op => values.push(self.scalar(op)?),
            }
            i += 1;
        }
        let mut values = values.into_iter();
        let Some(code) = values.next() else {
            return self.fail("an abbreviated record without a code");
        };
        Ok(Record {
            code,
            ops: values.collect(),
        })
    }
}

/// A writer of the same format, for the tests of the readers above it:
/// unabbreviated records, and abbreviated ones through [`Writer::abbrev`].
#[cfg(test)]
pub(crate) mod write {
    #[derive(Debug, Clone, Copy)]
    pub(crate) enum Op {
        Literal(u64),
        Fixed(u32),
        Vbr(u32),
        Array,
        Char6,
        Blob,
    }

    #[derive(Default)]
    pub(crate) struct Writer {
        out: Vec<u8>,
        bit: usize,
        /// Per open block: where its length goes, and its width.
        open: Vec<(usize, u32)>,
        width: u32,
    }

    impl Writer {
        pub(crate) fn new() -> Self {
            Writer {
                out: vec![0x42, 0x43, 0xC0, 0xDE],
                bit: 32,
                open: Vec::new(),
                width: 2,
            }
        }

        pub(crate) fn fixed(&mut self, value: u64, width: u32) {
            for i in 0..width {
                if self.bit / 8 == self.out.len() {
                    self.out.push(0);
                }
                self.out[self.bit / 8] |= ((value >> i & 1) as u8) << (self.bit % 8);
                self.bit += 1;
            }
        }

        pub(crate) fn vbr(&mut self, mut value: u64, width: u32) {
            let high = 1u64 << (width - 1);
            while value >= high {
                self.fixed(value & (high - 1) | high, width);
                value >>= width - 1;
            }
            self.fixed(value, width);
        }

        fn align(&mut self) {
            self.bit = self.bit.next_multiple_of(32);
            self.out.resize(self.bit / 8, 0);
        }

        pub(crate) fn enter(&mut self, id: u64, width: u32) {
            self.fixed(1, self.width);
            self.vbr(id, 8);
            self.vbr(u64::from(width), 4);
            self.align();
            self.open.push((self.out.len(), self.width));
            self.fixed(0, 32);
            self.width = width;
        }

        pub(crate) fn exit(&mut self) {
            self.fixed(0, self.width);
            self.align();
            let (at, width) = self.open.pop().unwrap();
            let words = ((self.out.len() - at - 4) / 4) as u32;
            self.out[at..at + 4].copy_from_slice(&words.to_le_bytes());
            self.width = width;
        }

        pub(crate) fn record(&mut self, code: u64, ops: &[u64]) {
            self.fixed(3, self.width);
            self.vbr(code, 6);
            self.vbr(ops.len() as u64, 6);
            for &op in ops {
                self.vbr(op, 6);
            }
        }

        /// Defines an abbreviation in the open block (in `BLOCKINFO`: for
        /// the block of the last `SETBID`).
        pub(crate) fn abbrev(&mut self, ops: &[Op]) {
            self.fixed(2, self.width);
            self.vbr(ops.len() as u64, 5);
            for op in ops {
                let (encoding, width) = match *op {
                    Op::Literal(v) => {
                        self.fixed(1, 1);
                        self.vbr(v, 8);
                        continue;
                    }
                    Op::Fixed(w) => (1, Some(w)),
                    Op::Vbr(w) => (2, Some(w)),
                    Op::Array => (3, None),
                    Op::Char6 => (4, None),
                    Op::Blob => (5, None),
                };
                self.fixed(0, 1);
                self.fixed(encoding, 3);
                if let Some(w) = width {
                    self.vbr(u64::from(w), 5);
                }
            }
        }

        fn scalar(&mut self, op: Op, value: u64) {
            match op {
                Op::Literal(_) => {}
                Op::Fixed(w) => self.fixed(value, w),
                Op::Vbr(w) => self.vbr(value, w),
                Op::Char6 => {
                    let at = super::CHAR6
                        .iter()
                        .position(|&c| u64::from(c) == value)
                        .unwrap();
                    self.fixed(at as u64, 6);
                }
                Op::Array | Op::Blob => unreachable!(),
            }
        }

        /// A record through abbreviation `id` (4 and up), which is `ops`;
        /// `values` are the code and the operands.
        pub(crate) fn abbreviated(&mut self, id: u64, ops: &[Op], values: &[u64]) {
            self.fixed(id, self.width);
            let mut next = 0;
            for (i, op) in ops.iter().enumerate() {
                match op {
                    Op::Array => {
                        let rest = &values[next..];
                        self.vbr(rest.len() as u64, 6);
                        for &v in rest {
                            self.scalar(ops[i + 1], v);
                        }
                        return;
                    }
                    Op::Blob => {
                        let rest = &values[next..];
                        self.vbr(rest.len() as u64, 6);
                        self.align();
                        self.out.extend(rest.iter().map(|&v| v as u8));
                        self.bit = self.out.len() * 8;
                        self.align();
                        return;
                    }
                    _ => {
                        self.scalar(*op, values[next]);
                        next += 1;
                    }
                }
            }
        }

        pub(crate) fn finish(mut self) -> Vec<u8> {
            assert!(self.open.is_empty());
            self.align();
            self.out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::write::{Op, Writer};
    use super::*;

    fn record(code: u64, ops: &[u64]) -> Item {
        Item::Record(Record {
            code,
            ops: ops.to_vec(),
        })
    }

    #[test]
    fn unabbreviated_records_and_nested_blocks() {
        let mut w = Writer::new();
        w.enter(8, 3);
        w.record(1, &[1]);
        w.enter(17, 4);
        w.record(7, &[32]);
        w.record(21, &[0, 0, 5, 1 << 40]);
        w.exit();
        w.record(2, &[100, 120, 105, 108]);
        w.exit();
        let blocks = parse(&w.finish()).unwrap();
        let inner = Block {
            id: 17,
            items: vec![record(7, &[32]), record(21, &[0, 0, 5, 1 << 40])],
        };
        let outer = Block {
            id: 8,
            items: vec![
                record(1, &[1]),
                Item::Block(inner),
                record(2, &[100, 120, 105, 108]),
            ],
        };
        assert_eq!(blocks, vec![outer]);
    }

    #[test]
    fn every_abbreviation_encoding() {
        let scalars = [
            Op::Literal(9),
            Op::Fixed(7),
            Op::Vbr(4),
            Op::Char6,
            Op::Fixed(0),
        ];
        let array = [Op::Literal(4), Op::Vbr(6), Op::Array, Op::Char6];
        let fixed_array = [Op::Fixed(3), Op::Array, Op::Fixed(8)];
        let blob = [Op::Literal(30), Op::Vbr(6), Op::Blob];
        let mut w = Writer::new();
        w.enter(8, 3);
        w.abbrev(&scalars);
        w.abbrev(&array);
        w.abbrev(&fixed_array);
        w.abbrev(&blob);
        w.abbreviated(4, &scalars, &[9, 127, 1000, u64::from(b'_'), 0]);
        w.abbreviated(
            5,
            &array,
            &[
                4,
                77,
                u64::from(b'd'),
                u64::from(b'x'),
                u64::from(b'.'),
                u64::from(b'9'),
            ],
        );
        w.abbreviated(6, &fixed_array, &[5, 0, 255, 7]);
        w.abbreviated(7, &blob, &[30, 12, 1, 2, 3, 4, 5]);
        w.record(3, &[]);
        w.exit();
        let blocks = parse(&w.finish()).unwrap();
        let expected = vec![
            record(9, &[127, 1000, u64::from(b'_'), 0]),
            record(
                4,
                &[
                    77,
                    u64::from(b'd'),
                    u64::from(b'x'),
                    u64::from(b'.'),
                    u64::from(b'9'),
                ],
            ),
            record(5, &[0, 255, 7]),
            record(30, &[12, 1, 2, 3, 4, 5]),
            record(3, &[]),
        ];
        assert_eq!(blocks[0].items, expected);
    }

    #[test]
    fn blockinfo_abbreviations_reach_their_block_only() {
        let abbrev = [Op::Literal(1), Op::Array, Op::Fixed(8)];
        let mut w = Writer::new();
        w.enter(0, 2);
        w.record(1, &[14]);
        w.abbrev(&abbrev);
        w.exit();
        w.enter(8, 3);
        w.enter(14, 4);
        // The block's own abbreviations number after BLOCKINFO's.
        w.abbrev(&[Op::Literal(2), Op::Vbr(8)]);
        w.abbreviated(4, &abbrev, &[1, 3, 109, 97]);
        w.abbreviated(5, &[Op::Literal(2), Op::Vbr(8)], &[2, 300]);
        w.exit();
        w.exit();
        let bytes = w.finish();
        let blocks = parse(&bytes).unwrap();
        assert_eq!(blocks.len(), 1);
        let symtab = blocks[0].blocks(14).next().unwrap();
        assert_eq!(
            symtab.items,
            vec![record(1, &[3, 109, 97]), record(2, &[300])]
        );

        // The same abbreviation id in another block is undefined.
        let mut w = Writer::new();
        w.enter(0, 2);
        w.record(1, &[14]);
        w.abbrev(&abbrev);
        w.exit();
        w.enter(8, 3);
        w.abbreviated(4, &abbrev, &[1, 3]);
        w.exit();
        assert_eq!(
            parse(&w.finish()).unwrap_err().what,
            "an abbreviation id nothing defined"
        );
    }

    #[test]
    fn malformed_streams_are_errors() {
        assert_eq!(parse(b"DXBC").unwrap_err().what, "no LLVM bitcode magic");
        assert_eq!(
            parse(&[0x42, 0x43, 0xC0, 0xDE, 1]).unwrap_err().what,
            "length is not a multiple of 32 bits"
        );

        let mut w = Writer::new();
        w.enter(8, 3);
        w.record(1, &[1]);
        w.exit();
        let good = w.finish();
        assert!(parse(&good).is_ok());

        // Every truncation at a word, and a length that overruns.
        for cut in (8..good.len()).step_by(4) {
            assert!(parse(&good[..cut]).is_err(), "cut at {cut}");
        }
        let mut long = good.clone();
        long[8] += 1;
        assert!(parse(&long).is_err());
        // A record where a block must start.
        let mut stray = good.clone();
        stray.extend([3, 0, 0, 0]);
        assert_eq!(
            parse(&stray).unwrap_err().what,
            "a top-level entry that is not a block"
        );
    }

    #[test]
    fn a_count_past_the_end_does_not_allocate() {
        let mut w = Writer::new();
        w.enter(8, 3);
        w.fixed(3, 3);
        w.vbr(1, 6);
        w.vbr(u64::from(u32::MAX), 6);
        w.exit();
        assert_eq!(parse(&w.finish()).unwrap_err().what, "a count past the end");
    }
}

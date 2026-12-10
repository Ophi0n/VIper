//! The types of the language: bit-vectors of 1, 16, 32 and 64 bits, and binary32 floats
//! held as their bits.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Ty {
    I1,
    I16,
    I32,
    I64,
    F32,
}

pub const ALL: [Ty; 5] = [Ty::I1, Ty::I16, Ty::I32, Ty::I64, Ty::F32];

impl Ty {
    pub fn bits(self) -> u32 {
        match self {
            Ty::I1 => 1,
            Ty::I16 => 16,
            Ty::I32 | Ty::F32 => 32,
            Ty::I64 => 64,
        }
    }

    pub fn mask(self) -> u64 {
        u64::MAX >> (64 - self.bits())
    }

    pub fn is_int(self) -> bool {
        self != Ty::F32
    }

    /// A value of this type read as a signed integer.
    pub fn signed(self, x: u64) -> i64 {
        let shift = 64 - self.bits();
        ((x << shift) as i64) >> shift
    }

    pub fn name(self) -> &'static str {
        match self {
            Ty::I1 => "i1",
            Ty::I16 => "i16",
            Ty::I32 => "i32",
            Ty::I64 => "i64",
            Ty::F32 => "f32",
        }
    }

    pub fn parse(s: &str) -> Option<Ty> {
        ALL.into_iter().find(|t| t.name() == s)
    }

    /// The SMT-LIB sort of its values: every type is a bit-vector, a float its bits.
    pub fn sort(self) -> String {
        format!("(_ BitVec {})", self.bits())
    }
}

impl std::fmt::Display for Ty {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

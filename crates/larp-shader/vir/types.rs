//! What a value is: its class (how many of it there are) and its shape (how wide it is).
//!
//! # Classes
//!
//! Three classes are numbers, from most to least constrained:
//!
//! - [`Class::Draw`]: one number for every invocation of the draw or dispatch.
//! - [`Class::Wave`]: one number per console wave: what an SGPR holds.
//! - [`Class::Lane`]: one number per lane: a VGPR dword.
//!
//! Two are not numbers:
//!
//! - [`Class::Mask`]: one bit per lane, which the console keeps in a scalar register pair,
//!   VCC or EXEC. The same 32 bits are a number for `s_mov_b32` and a mask for
//!   `v_cndmask_b32`: the class is decided by the use, never by the register.
//! - [`Class::Flag`]: one bit per wave (SCC).
//!
//! `Wave` is a console notion. The console groups invocations into waves its own way; a
//! host groups them otherwise (another width, another order, helper lanes). A `Wave` value
//! that is not `Draw` therefore has no host counterpart unless the host wave is the
//! console wave: today's lowering makes it a value of each invocation, which is exact
//! only for programs whose results do not depend on the grouping
//! (`docs/viper/vir-design.md`, "Target-specialised backends"). `Draw` is the one class
//! that is provable from the program and means the same on every host.
//!
//! `Draw` is never the declared class of what an instruction writes: it is proven
//! ([`super::check`]). A flag can be the same for every invocation too; the checker keeps
//! that beside the class (a finding of this work: the lattice wants an extent for flags).
//!
//! # Conversions
//!
//! No value changes class silently. The conversions are nodes of the expression language
//! ([`super::spec::Expr`]): `Broadcast` (Wave to Lane), `FirstLane` (Lane to Wave, exact
//! only where the operand is the same in every active lane or the host wave is the
//! console's), `AsMask` (a Wave number read as a mask), `MaskWord` (a mask read as a Wave
//! number), `MaskBit` (the lane's bit of a mask, a Lane boolean), `Any` (Mask to Flag) and
//! `Ballot` (a Lane boolean of the active lanes, as a Mask).
//!
//! # Shapes
//!
//! A register dword is 32 bits whose meaning (i32, u32, f32) the operation gives. Two
//! narrower shapes exist so that what is not a whole dword is visible: a half (an f16 in
//! the low 16 bits; writing one needs `WithLow`, which names the half that stays) and a
//! bit (a boolean).

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Class {
    Draw,
    Wave,
    Lane,
    Mask,
    Flag,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Shape {
    Word,
    Half,
    Bit,
}

/// How far a number or boolean of an expression reaches: a constant has every extent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Extent {
    Any,
    Wave,
    Lane,
}

/// The type of an expression.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Ty {
    Num(Extent, Shape),
    Mask,
}

impl Ty {
    /// The class a value of this type is written as (a wave boolean is a flag); `None`
    /// for what no register holds (a half, a lane boolean).
    pub fn class(self) -> Option<Class> {
        match self {
            Ty::Mask => Some(Class::Mask),
            Ty::Num(Extent::Wave | Extent::Any, Shape::Bit) => Some(Class::Flag),
            Ty::Num(_, Shape::Bit | Shape::Half) => None,
            Ty::Num(Extent::Lane, Shape::Word) => Some(Class::Lane),
            Ty::Num(_, Shape::Word) => Some(Class::Wave),
        }
    }
}

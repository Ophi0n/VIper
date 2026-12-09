//! Which `dx.op` opcodes and function classes PC DXIL defines, and from
//! which DXIL version on.

use crate::ops_table::OPS;

/// How many opcodes each DXIL 1.x defines (`NumOpCodes_Dxil_1_x`): opcode
/// n belongs to the first version whose count is above n.
const COUNTS: [u32; 11] = [137, 139, 141, 162, 165, 216, 222, 226, 258, 312, 345];

/// The opcodes from here up are those of DXC's experimental table
/// (`OpCodeTableID::ExperimentalOps` in the high half).
pub const EXPERIMENTAL: i64 = 0x8000_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    /// A PC operation: its name, the class its `dx.op` function is named
    /// after, and the first DXIL minor version that has it.
    Pc {
        name: &'static str,
        class: &'static str,
        minor: u32,
    },
    /// A number PC DXIL reserves and gives no meaning.
    Reserved,
    /// Not a PC opcode.
    Unknown,
}

pub fn lookup(opcode: i64) -> Op {
    let Some(&(name, class)) = usize::try_from(opcode).ok().and_then(|n| OPS.get(n)) else {
        return Op::Unknown;
    };
    if class == "reserved" {
        return Op::Reserved;
    }
    let minor = COUNTS
        .iter()
        .position(|&count| opcode < i64::from(count))
        .expect("the table ends with the last count");
    Op::Pc {
        name,
        class,
        minor: minor as u32,
    }
}

/// The class in a `dx.op` function's name: `dx.op.<class>[.<overload>]`.
pub fn class_of(function: &str) -> Option<&str> {
    function.strip_prefix("dx.op.")?.split('.').next()
}

pub fn is_class(class: &str) -> bool {
    class != "reserved" && OPS.iter().any(|&(_, c)| c == class)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_the_public_one() {
        assert_eq!(OPS.len() as u32, COUNTS[10]);
        let pc = |name, class, minor| Op::Pc { name, class, minor };
        assert_eq!(lookup(4), pc("LoadInput", "loadInput", 0));
        assert_eq!(lookup(59), pc("CBufferLoadLegacy", "cbufferLoadLegacy", 0));
        assert_eq!(lookup(136), pc("WavePrefixBitCount", "wavePrefixOp", 0));
        assert_eq!(lookup(137), pc("AttributeAtVertex", "attributeAtVertex", 1));
        assert_eq!(lookup(139), pc("RawBufferLoad", "rawBufferLoad", 2));
        assert_eq!(
            lookup(179),
            pc("RayQuery_TraceRayInline", "rayQuery_TraceRayInline", 5)
        );
        assert_eq!(lookup(216), pc("AnnotateHandle", "annotateHandle", 6));
        assert_eq!(
            lookup(218),
            pc("CreateHandleFromHeap", "createHandleFromHeap", 6)
        );
        assert_eq!(lookup(222), pc("QuadVote", "quadVote", 7));
        assert_eq!(lookup(226), Op::Reserved);
        assert_eq!(lookup(258), pc("AllocateRayQuery2", "allocateRayQuery2", 9));
        assert_eq!(
            lookup(344),
            pc("IsDebuggingEnabled", "isDebuggingEnabled", 10)
        );
        assert_eq!(lookup(345), Op::Unknown);
        assert_eq!(lookup(-1), Op::Unknown);
        assert_eq!(lookup(EXPERIMENTAL), Op::Unknown);
    }

    #[test]
    fn classes_by_function_name() {
        assert_eq!(class_of("dx.op.createHandle"), Some("createHandle"));
        assert_eq!(class_of("dx.op.binary.f32"), Some("binary"));
        assert_eq!(
            class_of("dx.op.rayQuery_StateScalar.i32"),
            Some("rayQuery_StateScalar")
        );
        assert_eq!(class_of("llvm.lifetime.start"), None);
        assert!(is_class("unary") && is_class("cbufferLoadLegacy"));
        assert!(!is_class("reserved") && !is_class("xboxThing"));
    }
}

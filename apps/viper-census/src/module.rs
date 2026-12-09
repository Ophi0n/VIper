//! An LLVM 3.7 module (the bitcode DXIL fixes) as far as the census reads
//! it: types, globals, functions, constants, metadata, and in each function
//! body the calls with their first argument (codes from LLVM's
//! `LLVMBitCodes.h`).
//!
//! Values are numbered as the reader of LLVM numbers them: globals,
//! functions and aliases in record order, then the module's constants; in
//! a body the function's arguments, its constants, then every instruction
//! that yields a value. A call names its callee and arguments by distance
//! back from the instruction's own number (module version 1), so a body is
//! walked whole, and an instruction code this reader does not know is an
//! error: past it the numbers would be wrong.

use std::collections::BTreeMap;
use std::fmt;

use crate::bitstream::{self, Block, Item, Record};

const MODULE: u64 = 8;
const PARAMATTR: u64 = 9;
const PARAMATTR_GROUP: u64 = 10;
const CONSTANTS: u64 = 11;
const FUNCTION: u64 = 12;
const VALUE_SYMTAB: u64 = 14;
const METADATA: u64 = 15;
const METADATA_ATTACHMENT: u64 = 16;
const TYPE_NEW: u64 = 17;
const USELIST: u64 = 18;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    Bitstream(bitstream::Error),
    Module(&'static str),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Bitstream(e) => e.fmt(f),
            Error::Module(what) => write!(f, "module: {what}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<bitstream::Error> for Error {
    fn from(e: bitstream::Error) -> Self {
        Error::Bitstream(e)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Type {
    Void,
    Half,
    Float,
    Double,
    Int(u64),
    Pointer(u64),
    Function {
        ret: u64,
        params: Vec<u64>,
    },
    Struct {
        name: Option<String>,
        fields: Vec<u64>,
    },
    Array(u64, u64),
    Vector(u64, u64),
    Label,
    Metadata,
    /// A type code DXIL has no use for.
    Other(u64),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Function {
    pub name: String,
    /// Its function type.
    pub ty: u64,
    /// Declared only: an external function.
    pub declaration: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Value {
    Global(u32),
    Function(u32),
    Int(i64),
    /// Any other constant, an argument or an instruction's result.
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Metadata {
    String(String),
    /// A value of the module, with its type.
    Value {
        ty: u64,
        value: Value,
    },
    /// Operands; `None` is `null`.
    Node(Vec<Option<u32>>),
    /// Debug information and the like.
    Other,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Module {
    pub triple: String,
    pub datalayout: String,
    pub types: Vec<Type>,
    /// Global variables: name and type as recorded.
    pub globals: Vec<(String, u64)>,
    pub functions: Vec<Function>,
    pub metadata: Vec<Metadata>,
    pub named: Vec<(String, Vec<u32>)>,
    /// How often each function is called with each constant integer first
    /// argument (`None`: without one, a `dx.op` call's opcode not constant).
    pub calls: BTreeMap<(u32, Option<i64>), u32>,
    pub instructions: u32,
}

/// The module of a bitcode stream.
pub fn parse(bitcode: &[u8]) -> Result<Module, Error> {
    let blocks = bitstream::parse(bitcode)?;
    let [block] = &blocks[..] else {
        return Err(Error::Module("not exactly one top-level block"));
    };
    if block.id != MODULE {
        return Err(Error::Module("the top-level block is not a module"));
    }
    let mut m = Module::default();
    let mut values = Vec::new();
    let mut bodies = Vec::new();
    let mut version = None;
    for item in &block.items {
        match item {
            Item::Record(r) => match r.code {
                1 => version = r.ops.first().copied(),
                2 => m.triple = text(&r.ops),
                3 => m.datalayout = text(&r.ops),
                7 => {
                    values.push(Value::Global(m.globals.len() as u32));
                    m.globals.push((String::new(), op(r, 0)?));
                }
                8 => {
                    values.push(Value::Function(m.functions.len() as u32));
                    m.functions.push(Function {
                        name: String::new(),
                        ty: op(r, 0)?,
                        declaration: op(r, 2)? != 0,
                    });
                }
                9 | 14 => values.push(Value::Other),
                // asm, section and collector names, comdats, the symbol table's place
                4 | 5 | 6 | 11 | 12 | 13 => {}
                _ => return Err(Error::Module("an unknown module record")),
            },
            Item::Block(b) => match b.id {
                TYPE_NEW => m.types = types(b)?,
                CONSTANTS => constants(b, &m.types, &mut values)?,
                METADATA => metadata(b, &values, &mut m)?,
                VALUE_SYMTAB => names(b, &values, &mut m)?,
                FUNCTION => bodies.push(b),
                PARAMATTR | PARAMATTR_GROUP | USELIST => {}
                _ => return Err(Error::Module("an unknown block in the module")),
            },
        }
    }
    if version != Some(1) {
        return Err(Error::Module(
            "not module version 1 (relative value numbers)",
        ));
    }
    let defined: Vec<u32> = (0..m.functions.len() as u32)
        .filter(|&f| !m.functions[f as usize].declaration)
        .collect();
    if defined.len() != bodies.len() {
        return Err(Error::Module(
            "function bodies and definitions differ in number",
        ));
    }
    for (&function, body) in defined.iter().zip(bodies) {
        walk(body, function, &values, &mut m)?;
    }
    Ok(m)
}

impl Module {
    /// The function type of `function`: recorded as such or through a pointer.
    fn signature(&self, function: u32) -> Result<(u64, &[u64]), Error> {
        let mut ty = self
            .types
            .get(self.functions[function as usize].ty as usize);
        if let Some(Type::Pointer(to)) = ty {
            ty = self.types.get(*to as usize);
        }
        match ty {
            Some(Type::Function { ret, params }) => Ok((*ret, params)),
            _ => Err(Error::Module("a function without a function type")),
        }
    }

    /// The name of the struct `ty` is, points to or is an array of.
    pub fn struct_name(&self, ty: u64) -> Option<&str> {
        match self.types.get(ty as usize)? {
            Type::Struct { name, .. } => name.as_deref(),
            Type::Pointer(to) | Type::Array(_, to) => self.struct_name(*to),
            _ => None,
        }
    }

    pub fn named(&self, name: &str) -> Option<&[u32]> {
        self.named
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, nodes)| &nodes[..])
    }

    /// The operands of node `id`.
    pub fn node(&self, id: u32) -> Option<&[Option<u32>]> {
        match self.metadata.get(id as usize)? {
            Metadata::Node(ops) => Some(ops),
            _ => None,
        }
    }

    pub fn string(&self, id: Option<u32>) -> Option<&str> {
        match self.metadata.get(id? as usize)? {
            Metadata::String(s) => Some(s),
            _ => None,
        }
    }

    pub fn int(&self, id: Option<u32>) -> Option<i64> {
        match self.metadata.get(id? as usize)? {
            Metadata::Value {
                value: Value::Int(v),
                ..
            } => Some(*v),
            _ => None,
        }
    }
}

fn op(r: &Record, at: usize) -> Result<u64, Error> {
    r.ops
        .get(at)
        .copied()
        .ok_or(Error::Module("a record too short"))
}

fn text(chars: &[u64]) -> String {
    chars.iter().map(|&c| c as u8 as char).collect()
}

fn types(block: &Block) -> Result<Vec<Type>, Error> {
    let mut out = Vec::new();
    let mut name = None;
    for r in block.records() {
        out.push(match r.code {
            1 => continue,
            2 => Type::Void,
            3 => Type::Float,
            4 => Type::Double,
            5 => Type::Label,
            7 => Type::Int(op(r, 0)?),
            8 => Type::Pointer(op(r, 0)?),
            10 => Type::Half,
            11 => Type::Array(op(r, 0)?, op(r, 1)?),
            12 => Type::Vector(op(r, 0)?, op(r, 1)?),
            16 => Type::Metadata,
            18 => Type::Struct {
                name: None,
                fields: r.ops.get(1..).unwrap_or_default().to_vec(),
            },
            19 => {
                name = Some(text(&r.ops));
                continue;
            }
            // an opaque struct, and a named one: both take the name before them
            6 => Type::Struct {
                name: name.take(),
                fields: Vec::new(),
            },
            20 => Type::Struct {
                name: name.take(),
                fields: r.ops.get(1..).unwrap_or_default().to_vec(),
            },
            21 => Type::Function {
                ret: op(r, 1)?,
                params: r.ops[2..].to_vec(),
            },
            9 => Type::Function {
                ret: op(r, 2)?,
                params: r.ops[3..].to_vec(),
            },
            13 | 14 | 15 | 17 | 22 => Type::Other(r.code),
            _ => return Err(Error::Module("an unknown type record")),
        });
    }
    Ok(out)
}

/// The constants of a block, each the next value.
fn constants(block: &Block, types: &[Type], values: &mut Vec<Value>) -> Result<(), Error> {
    let mut integer = false;
    for r in block.records() {
        values.push(match r.code {
            1 => {
                integer = matches!(types.get(op(r, 0)? as usize), Some(Type::Int(_)));
                continue;
            }
            // null: zero for an integer type
            2 if integer => Value::Int(0),
            4 => {
                let v = op(r, 0)?;
                let magnitude = (v >> 1) as i64;
                Value::Int(match (v & 1, v) {
                    (0, _) => magnitude,
                    (_, 1) => i64::MIN,
                    _ => -magnitude,
                })
            }
            _ => Value::Other,
        });
    }
    Ok(())
}

fn metadata(block: &Block, values: &[Value], m: &mut Module) -> Result<(), Error> {
    let mut name = None;
    for r in block.records() {
        m.metadata.push(match r.code {
            1 => Metadata::String(text(&r.ops)),
            2 => Metadata::Value {
                ty: op(r, 0)?,
                value: *values
                    .get(op(r, 1)? as usize)
                    .ok_or(Error::Module("metadata of a value not yet defined"))?,
            },
            3 | 5 => Metadata::Node(
                r.ops
                    .iter()
                    .map(|&o| o.checked_sub(1).map(|id| id as u32))
                    .collect(),
            ),
            4 => {
                name = Some(text(&r.ops));
                continue;
            }
            10 => {
                let name = name
                    .take()
                    .ok_or(Error::Module("named metadata without its name"))?;
                m.named
                    .push((name, r.ops.iter().map(|&o| o as u32).collect()));
                continue;
            }
            // kinds and attachments define no node
            6 | 11 => continue,
            7..=9 | 12..=32 => Metadata::Other,
            _ => return Err(Error::Module("an unknown metadata record")),
        });
    }
    Ok(())
}

fn names(block: &Block, values: &[Value], m: &mut Module) -> Result<(), Error> {
    for r in block.records() {
        // entry: value, name; function entry: value, offset, name
        let name = match r.code {
            1 => text(r.ops.get(1..).unwrap_or_default()),
            3 => text(r.ops.get(2..).unwrap_or_default()),
            _ => continue,
        };
        match values.get(op(r, 0)? as usize) {
            Some(Value::Global(g)) => m.globals[*g as usize].0 = name,
            Some(Value::Function(f)) => m.functions[*f as usize].name = name,
            Some(_) => {}
            None => return Err(Error::Module("a name for no value")),
        }
    }
    Ok(())
}

/// Whether an instruction yields a value: `None` for a call (by its
/// callee) and for codes not known here.
fn yields(code: u64) -> Option<bool> {
    match code {
        // binop, cast, old gep, select, extractelt, insertelt, shufflevec, cmp, phi, alloca,
        // load, va_arg, extractval, insertval, cmp2, vselect, old inbounds gep, old cmpxchg,
        // atomicrmw, old landingpad, atomic load, gep, cmpxchg, landingpad
        2..=9 | 16 | 19 | 20 | 23 | 26..=30 | 37 | 38 | 40 | 41 | 43 | 46 | 47 => Some(true),
        // declareblocks, ret, br, switch, unreachable, old store, indirectbr, debug locations,
        // fence, resume, old atomic store, store, atomic store
        1 | 10 | 11 | 12 | 15 | 24 | 31 | 33 | 35 | 36 | 39 | 42 | 44 | 45 => Some(false),
        _ => None,
    }
}

fn walk(body: &Block, function: u32, module_values: &[Value], m: &mut Module) -> Result<(), Error> {
    let mut values = module_values.to_vec();
    let arguments = m.signature(function)?.1.len();
    values.resize(values.len() + arguments, Value::Other);
    for item in &body.items {
        let r = match item {
            Item::Record(r) => r,
            Item::Block(b) => {
                match b.id {
                    CONSTANTS => constants(b, &m.types, &mut values)?,
                    VALUE_SYMTAB | METADATA | METADATA_ATTACHMENT | USELIST => {}
                    _ => return Err(Error::Module("an unknown block in a function")),
                }
                continue;
            }
        };
        if r.code != 1 {
            m.instructions += 1;
        }
        let yields = match (r.code, yields(r.code)) {
            (34, _) => call(r, &values, m)?,
            (_, Some(yields)) => yields,
            _ => return Err(Error::Module("an instruction this reader does not know")),
        };
        if yields {
            values.push(Value::Other);
        }
    }
    Ok(())
}

/// Counts a call: `[attributes, convention, (type), callee, arguments...]`.
/// Returns whether it yields a value.
fn call(r: &Record, values: &[Value], m: &mut Module) -> Result<bool, Error> {
    let next = values.len() as u64;
    let explicit = op(r, 1)? >> 15 & 1 != 0;
    let at = 2 + usize::from(explicit);
    let back = |distance: u64| {
        next.checked_sub(distance)
            .and_then(|v| values.get(v as usize))
    };
    let Some(Value::Function(callee)) = back(op(r, at)?) else {
        return Err(Error::Module(
            "a call of something that is no function of the module",
        ));
    };
    let first = match r.ops.get(at + 1).and_then(|&d| back(d)) {
        Some(Value::Int(v)) => Some(*v),
        _ => None,
    };
    *m.calls.entry((*callee, first)).or_default() += 1;
    let (ret, _) = m.signature(*callee)?;
    Ok(m.types.get(ret as usize) != Some(&Type::Void))
}

/// Modules for the tests of this crate, written record by record.
#[cfg(test)]
pub(crate) mod testing {
    use crate::bitstream::write::{Op, Writer};

    pub(crate) fn chars(s: &str) -> Vec<u64> {
        s.bytes().map(u64::from).collect()
    }

    /// A metadata operand of [`Shader::node`].
    #[derive(Debug, Clone, Copy)]
    pub(crate) enum Md {
        Null,
        /// An `i32` (or wider) constant.
        Int(i64),
        Str(&'static str),
        /// A node made earlier.
        Node(u32),
        /// The entry function.
        Main,
    }

    /// A shader module: `void main()` calling `dx.op` functions of type
    /// `void (i32)` or `i32 (i32)`, with metadata. Types: 0 void, 1 i32,
    /// 2 `void (i32)`, 3 `i32 (i32)`, 4 `void ()`, 5 float, 6 half.
    pub(crate) struct Shader {
        pub(crate) triple: &'static str,
        /// Declarations: name and whether it returns `i32`.
        externals: Vec<(String, bool)>,
        /// Calls of main: declaration and its constant first argument.
        calls: Vec<(usize, Option<i64>)>,
        ints: Vec<i64>,
        mds: Vec<(u64, Vec<u64>)>,
        named: Vec<(String, Vec<u32>)>,
        /// Write real LLVM's forms: abbreviated records, `null` for zero.
        pub(crate) abbreviated: bool,
        pub(crate) half: bool,
    }

    impl Shader {
        pub(crate) fn new() -> Self {
            Shader {
                triple: "dxil-ms-dx",
                externals: Vec::new(),
                calls: Vec::new(),
                ints: Vec::new(),
                mds: Vec::new(),
                named: Vec::new(),
                abbreviated: false,
                half: false,
            }
        }

        fn external(&mut self, name: &str, returns: bool) -> usize {
            if let Some(at) = self.externals.iter().position(|(n, _)| n == name) {
                return at;
            }
            self.externals.push((name.to_owned(), returns));
            self.externals.len() - 1
        }

        fn int(&mut self, v: i64) -> u64 {
            let at = self.ints.iter().position(|&i| i == v).unwrap_or_else(|| {
                self.ints.push(v);
                self.ints.len() - 1
            });
            at as u64
        }

        /// A call of `name` with the opcode `first`.
        pub(crate) fn call(&mut self, name: &str, returns: bool, first: i64) {
            let f = self.external(name, returns);
            self.int(first);
            self.calls.push((f, Some(first)));
        }

        /// A call whose first argument is the result of the call before it.
        pub(crate) fn call_computed(&mut self, name: &str) {
            let f = self.external(name, false);
            self.calls.push((f, None));
        }

        fn md(&mut self, code: u64, ops: Vec<u64>) -> u32 {
            if let Some(at) = self.mds.iter().position(|m| *m == (code, ops.clone())) {
                return at as u32;
            }
            self.mds.push((code, ops));
            self.mds.len() as u32 - 1
        }

        pub(crate) fn node(&mut self, ops: &[Md]) -> u32 {
            let ops = ops
                .iter()
                .map(|op| match *op {
                    Md::Null => 0,
                    // value ids are fixed up when written: constants follow the functions
                    Md::Int(v) => {
                        let c = self.int(v);
                        u64::from(self.md(2, vec![1, c])) + 1
                    }
                    Md::Str(s) => u64::from(self.md(1, chars(s))) + 1,
                    Md::Node(n) => u64::from(n) + 1,
                    Md::Main => u64::from(self.md(2, vec![4, u64::MAX])) + 1,
                })
                .collect();
            self.md(3, ops)
        }

        pub(crate) fn name(&mut self, name: &str, nodes: &[u32]) {
            self.named.push((name.to_owned(), nodes.to_vec()));
        }

        /// `dx.version`, `dx.valver`, `dx.shaderModel` and `dx.entryPoints`
        /// with `properties` (tag, value pairs) and `resources`.
        pub(crate) fn dx(
            &mut self,
            stage: &'static str,
            model: (i64, i64),
            resources: Md,
            properties: &[Md],
        ) {
            let version = self.node(&[Md::Int(1), Md::Int(model.1)]);
            self.name("dx.version", &[version]);
            self.name("dx.valver", &[version]);
            let sm = self.node(&[Md::Str(stage), Md::Int(model.0), Md::Int(model.1)]);
            self.name("dx.shaderModel", &[sm]);
            let properties = match properties {
                [] => Md::Null,
                p => Md::Node(self.node(p)),
            };
            let entry = self.node(&[Md::Main, Md::Str("main"), Md::Null, resources, properties]);
            self.name("dx.entryPoints", &[entry]);
            if let Md::Node(r) = resources {
                self.name("dx.resources", &[r]);
            }
        }

        pub(crate) fn write(&self) -> Vec<u8> {
            let string = [Op::Literal(1), Op::Array, Op::Fixed(8)];
            let symbol = [Op::Literal(1), Op::Vbr(8), Op::Array, Op::Char6];
            let mut w = Writer::new();
            if self.abbreviated {
                w.enter(0, 2);
                w.record(1, &[15]);
                w.abbrev(&string);
                w.exit();
            }
            w.enter(8, 3);
            w.record(1, &[1]);
            w.enter(17, 4);
            w.record(1, &[7]);
            w.record(2, &[]);
            w.record(7, &[32]);
            w.record(21, &[0, 0, 1]);
            w.record(21, &[0, 1, 1]);
            w.record(21, &[0, 0]);
            w.record(3, &[]);
            if self.half {
                w.record(10, &[]);
            }
            w.exit();
            w.record(2, &chars(self.triple));
            // main first, then the declarations
            w.record(8, &[4, 0, 0, 0, 0, 0, 0, 0]);
            for (_, returns) in &self.externals {
                w.record(8, &[2 + u64::from(*returns), 0, 1, 0, 0, 0, 0, 0]);
            }
            let functions = 1 + self.externals.len() as u64;
            w.enter(11, 4);
            w.record(1, &[1]);
            for &v in &self.ints {
                match (v, self.abbreviated) {
                    (0, true) => w.record(2, &[]),
                    _ => w.record(
                        4,
                        &[if v < 0 {
                            (v.unsigned_abs() << 1) | 1
                        } else {
                            (v as u64) << 1
                        }],
                    ),
                }
            }
            w.exit();
            w.enter(15, 3);
            for (code, ops) in &self.mds {
                match (*code, self.abbreviated) {
                    (1, true) => {
                        let mut values = vec![1];
                        values.extend(ops);
                        w.abbreviated(4, &string, &values);
                    }
                    // a value: its constant's number, or main's
                    (2, _) if ops[1] == u64::MAX => w.record(2, &[ops[0], 0]),
                    (2, _) => w.record(2, &[ops[0], functions + ops[1]]),
                    _ => w.record(*code, ops),
                }
            }
            for (name, nodes) in &self.named {
                w.record(4, &chars(name));
                w.record(10, &nodes.iter().map(|&n| u64::from(n)).collect::<Vec<_>>());
            }
            w.exit();
            w.enter(14, 4);
            if self.abbreviated {
                w.abbrev(&symbol);
                let mut values = vec![1, 0];
                values.extend(chars("main"));
                w.abbreviated(4, &symbol, &values);
            } else {
                w.record(1, &[&[0][..], &chars("main")].concat());
            }
            for (i, (name, _)) in self.externals.iter().enumerate() {
                w.record(1, &[&[1 + i as u64][..], &chars(name)].concat());
            }
            w.exit();
            w.enter(12, 4);
            w.record(1, &[1]);
            let mut next = functions + self.ints.len() as u64;
            for &(f, first) in &self.calls {
                let argument = match first {
                    Some(v) => functions + self.ints.iter().position(|&i| i == v).unwrap() as u64,
                    None => next - 1,
                };
                w.record(34, &[0, 0, next - (1 + f as u64), next - argument]);
                next += u64::from(self.externals[f].1);
            }
            w.record(10, &[]);
            w.exit();
            w.exit();
            w.finish()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{Md, Shader};
    use super::*;

    fn calls(m: &Module) -> Vec<(&str, Option<i64>, u32)> {
        m.calls
            .iter()
            .map(|(&(f, first), &n)| (&m.functions[f as usize].name[..], first, n))
            .collect()
    }

    #[test]
    fn calls_with_their_opcodes() {
        for abbreviated in [false, true] {
            let mut s = Shader::new();
            s.abbreviated = abbreviated;
            s.call("dx.op.loadInput.i32", true, 4);
            s.call("dx.op.storeOutput.i32", false, 5);
            s.call("dx.op.loadInput.i32", true, 4);
            // zero: `null` in real LLVM's form
            s.call("dx.op.tempRegLoad.i32", true, 0);
            s.call("dx.op.unary.i32", true, -3);
            s.call_computed("dx.op.storeOutput.i32");
            let m = parse(&s.write()).unwrap();
            assert_eq!(m.triple, "dxil-ms-dx");
            assert_eq!(
                m.functions[0],
                Function {
                    name: "main".into(),
                    ty: 4,
                    declaration: false
                }
            );
            assert_eq!(m.instructions, 7);
            assert_eq!(
                calls(&m),
                vec![
                    ("dx.op.loadInput.i32", Some(4), 2),
                    ("dx.op.storeOutput.i32", None, 1),
                    ("dx.op.storeOutput.i32", Some(5), 1),
                    ("dx.op.tempRegLoad.i32", Some(0), 1),
                    ("dx.op.unary.i32", Some(-3), 1),
                ]
            );
        }
    }

    #[test]
    fn metadata_nodes_strings_and_values() {
        for abbreviated in [false, true] {
            let mut s = Shader::new();
            s.abbreviated = abbreviated;
            let inner = s.node(&[Md::Int(0), Md::Str("cb"), Md::Null, Md::Int(-1)]);
            let outer = s.node(&[Md::Node(inner), Md::Main]);
            s.name("dx.test", &[outer]);
            let m = parse(&s.write()).unwrap();
            let [outer] = m.named("dx.test").unwrap() else {
                panic!()
            };
            let [inner, main] = m.node(*outer).unwrap() else {
                panic!()
            };
            assert_eq!(
                m.metadata[main.unwrap() as usize],
                Metadata::Value {
                    ty: 4,
                    value: Value::Function(0)
                }
            );
            let ops = m.node(inner.unwrap()).unwrap();
            assert_eq!(m.int(ops[0]), Some(0));
            assert_eq!(m.string(ops[1]), Some("cb"));
            assert_eq!(ops[2], None);
            assert_eq!(m.int(ops[3]), Some(-1));
        }
    }

    #[test]
    fn what_the_reader_does_not_know_is_an_error() {
        use crate::bitstream::write::Writer;
        let module = |body: &dyn Fn(&mut Writer)| {
            let mut w = Writer::new();
            w.enter(8, 3);
            w.record(1, &[1]);
            w.enter(17, 4);
            w.record(2, &[]);
            w.record(21, &[0, 0]);
            w.exit();
            w.record(8, &[1, 0, 0]);
            body(&mut w);
            w.exit();
            parse(&w.finish())
        };
        let function = |code: u64| {
            module(&|w| {
                w.enter(12, 4);
                w.record(1, &[1]);
                w.record(code, &[]);
                w.exit();
            })
        };
        assert!(function(10).is_ok());
        assert_eq!(
            function(60),
            Err(Error::Module("an instruction this reader does not know"))
        );
        // A call back to a value that is no function, and to before the first value.
        let call = |distance| {
            module(&|w| {
                w.enter(12, 4);
                w.record(34, &[0, 0, distance]);
                w.exit();
            })
        };
        assert!(call(1).is_ok());
        assert!(call(2).is_err());
        assert_eq!(
            module(&|_| {}),
            Err(Error::Module(
                "function bodies and definitions differ in number"
            ))
        );
        assert_eq!(
            module(&|w| w.record(99, &[])),
            Err(Error::Module("an unknown module record"))
        );
    }
}

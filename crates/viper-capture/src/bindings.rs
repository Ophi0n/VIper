//! Whether a DXIL container binds only what a package's root signature declares: each
//! resource its `PSV0` part lists by register must be a root parameter, a range of a
//! table or a static sampler of the same class and space, visible to its stage. A variant
//! that binds anything else is `incompatible-binding`, as is a draw's stage that declares
//! other inputs or outputs than the captured one; views a shader takes from a directly
//! indexed heap are not listed there and are not checked.

use crate::manifest::{Parameter, RangeKind, RootLayout};

/// A resource bound by register, as `PSV0` lists it: kind 1 sampler, 2 CBV, 3 to 5 SRV
/// (typed, raw, structured), 6 to 9 UAV (the same, and structured with a counter).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Binding {
    pub kind: u32,
    pub space: u32,
    pub lower: u32,
    pub upper: u32,
}

impl Binding {
    fn class(&self) -> Option<char> {
        match self.kind {
            1 => Some('s'),
            2 => Some('b'),
            3..=5 => Some('t'),
            6..=9 => Some('u'),
            _ => None,
        }
    }

    /// A typed view, which a root descriptor cannot be.
    fn typed(&self) -> bool {
        matches!(self.kind, 3 | 6)
    }
}

impl std::fmt::Display for Binding {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let class = self.class().unwrap_or('?');
        if self.upper == self.lower {
            write!(
                f,
                "{class}{} space{} (PSV kind {})",
                self.lower, self.space, self.kind
            )
        } else {
            write!(
                f,
                "{class}{}..{} space{} (PSV kind {})",
                self.lower, self.upper, self.space, self.kind
            )
        }
    }
}

fn word(bytes: &[u8], at: usize) -> Result<u32, String> {
    bytes
        .get(at..at + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or_else(|| "a container cut short".to_owned())
}

/// The data of part `fourcc` of a DXBC container.
pub fn part<'a>(container: &'a [u8], fourcc: &[u8; 4]) -> Result<Option<&'a [u8]>, String> {
    if container.get(..4) != Some(b"DXBC") {
        return Err("no DXBC container".to_owned());
    }
    let count = word(container, 28)? as usize;
    for i in 0..count {
        let at = word(container, 32 + 4 * i)? as usize;
        let size = word(container, at + 4)? as usize;
        if container.get(at..at + 4) == Some(fourcc) {
            return container
                .get(at + 8..at + 8 + size)
                .map(Some)
                .ok_or_else(|| "a part cut short".to_owned());
        }
    }
    Ok(None)
}

/// The resources `container` binds by register.
pub fn read(container: &[u8]) -> Result<Vec<Binding>, String> {
    let psv = part(container, b"PSV0")?.ok_or("no PSV0 part: the bindings cannot be read")?;
    let info = word(psv, 0)? as usize;
    let count = word(psv, 4 + info)? as usize;
    if count == 0 {
        return Ok(Vec::new());
    }
    let stride = word(psv, 8 + info)? as usize;
    if stride < 16 {
        return Err(format!("PSV0 resource records of {stride} bytes"));
    }
    (0..count)
        .map(|i| {
            let at = 12 + info + i * stride;
            Ok(Binding {
                kind: word(psv, at)?,
                space: word(psv, at + 4)?,
                lower: word(psv, at + 8)?,
                upper: word(psv, at + 12)?,
            })
        })
        .collect()
}

fn class_of(kind: RangeKind) -> char {
    match kind {
        RangeKind::Srv => 't',
        RangeKind::Uav => 'u',
        RangeKind::Cbv => 'b',
        RangeKind::Sampler => 's',
    }
}

/// Whether `root` declares register `register` of `b`'s class and space to `stage` (a
/// `D3D12_SHADER_VISIBILITY`; 0: to any).
fn declared(root: &RootLayout, b: &Binding, class: char, register: u32, stage: u32) -> bool {
    let seen = |i: usize| stage == 0 || [0, stage].contains(&root.visibility_of(i));
    let here = |r: u32, s: u32| r == register && s == b.space;
    let root_view = |p: &Parameter| match *p {
        Parameter::Constants {
            register: r,
            space: s,
            ..
        }
        | Parameter::Cbv {
            register: r,
            space: s,
            ..
        } => class == 'b' && here(r, s),
        Parameter::Srv {
            register: r,
            space: s,
            ..
        } => class == 't' && !b.typed() && here(r, s),
        Parameter::Uav {
            register: r,
            space: s,
            ..
        } => class == 'u' && !b.typed() && here(r, s),
        Parameter::Table { ref ranges } => ranges.iter().any(|g| {
            class_of(g.kind) == class
                && g.space == b.space
                && register >= g.register
                && (g.count == u32::MAX || register - g.register < g.count)
        }),
    };
    let first = root.parameters.len();
    let parameter = (root.parameters.iter().enumerate()).any(|(i, p)| seen(i) && root_view(p));
    let sampler = (root.static_samplers.iter().enumerate())
        .any(|(n, s)| seen(first + n) && here(s.register, s.space));
    parameter || (class == 's' && sampler)
}

/// The `D3D12_SHADER_VISIBILITY` of a stage as a package names it; 0 (all) for compute.
pub fn visibility(stage: &str) -> u32 {
    match stage {
        "vertex" => 1,
        "pixel" => 5,
        _ => 0,
    }
}

/// The registers past which a binding's range is not walked one by one.
const MOST_REGISTERS: u32 = 1 << 16;

/// The first binding of `container` that `root` does not declare, said.
pub fn check(container: &[u8], root: &RootLayout) -> Result<(), String> {
    check_for(container, root, 0)
}

/// The first binding of `container` that `root` does not declare to `stage` (a
/// `D3D12_SHADER_VISIBILITY`: 1 the vertex stage, 5 the pixel stage), said.
pub fn check_for(container: &[u8], root: &RootLayout, stage: u32) -> Result<(), String> {
    for b in read(container)? {
        let Some(class) = b.class() else {
            return Err(format!("{b}: a binding of no known class"));
        };
        let last = if b.upper == u32::MAX {
            b.lower
        } else {
            b.upper.min(b.lower.saturating_add(MOST_REGISTERS))
        };
        if let Some(register) = (b.lower..=last).find(|&r| !declared(root, &b, class, r, stage)) {
            return Err(format!(
                "{b}: {class}{register} space{} is not in the package's root signature",
                b.space
            ));
        }
    }
    Ok(())
}

/// The signature parts a stage is linked to its neighbours by: its inputs, its outputs and
/// its patch constants.
const SIGNATURES: [&[u8; 4]; 3] = [b"ISG1", b"OSG1", b"PSG1"];

/// Whether `variant` declares the inputs and outputs `captured` does, said if not: a stage
/// of a draw that does not still links to its neighbour and writes its targets.
pub fn same_signatures(captured: &[u8], variant: &[u8]) -> Result<(), String> {
    for fourcc in SIGNATURES {
        if part(captured, fourcc)? != part(variant, fourcc)? {
            return Err(format!(
                "its {} part differs from the captured stage's: other inputs or outputs",
                String::from_utf8_lossy(fourcc)
            ));
        }
    }
    Ok(())
}

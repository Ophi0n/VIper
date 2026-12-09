//! The container parts beside the program, read as PC lays them out
//! (the DirectXShaderCompiler's `DxilContainer.h` and
//! `DxilPipelineStateValidation.h`): a part that does not read so is
//! reported as not PC-shaped.
//!
//! ```text
//! ISG1/OSG1/PSG1  u32 count, u32 8, rows of 32 bytes: stream, name offset,
//!                 semantic index, system value, component type, register,
//!                 u8 mask, u8 read/write mask, u16 0, minimum precision
//! PSV0            u32 info size (24, 36, 48, 52 and up by version), info:
//!                   +0   16 bytes of stage data (below)
//!                   +16  minimum, maximum wave lanes
//!                   +24  u8 stage, u8 uses view id, u16, u8 input, output
//!                        and patch-or-primitive element counts  (from 36)
//!                   +36  thread-group size                       (from 48)
//!                   +48  entry name, an offset in the strings    (from 52)
//!                 u32 resource count, u32 record size (16 or 24), records:
//!                 type, space, lower, upper bound, from 24: kind, flags
//!                 from info size 36: u32 size + strings, u32 count +
//!                 semantic indices, u32 element size (16) + elements:
//!                 name offset, indices offset, u8 rows, start row, columns
//!                 (low 4 bits) and start column, semantic kind, component
//!                 type, interpolation mode, dynamic mask and stream, 0
//! stage data      vertex: u8 writes position; pixel: u8 writes depth, u8
//!                 runs per sample; mesh: u32 shared bytes, u32, u32 payload
//!                 bytes, u16 maximum vertices, u16 maximum primitives
//! SFI0            u64 feature flags
//! HASH            u32 flags (1: of the source too), 16 bytes
//! RTS0            u32 version (1: 1.0, 2: 1.1, 3: 1.2), parameter count and
//!                 offset, static sampler count and offset, flags;
//!                 parameter: type, visibility, payload offset
//! ```

use crate::dxil::{Class, Resource};

type Shaped<T> = Result<T, &'static str>;

fn u32_at(data: &[u8], at: usize) -> Shaped<u32> {
    data.get(at..at.wrapping_add(4))
        .map(|b| u32::from_le_bytes(b.try_into().expect("4 bytes")))
        .ok_or("truncated")
}

/// The string at `at` of a table of strings that end in zero.
fn string_at(table: &[u8], at: usize) -> Shaped<String> {
    let from = table.get(at..).ok_or("a name out of bounds")?;
    let end = from
        .iter()
        .position(|&b| b == 0)
        .ok_or("a name without its end")?;
    Ok(String::from_utf8_lossy(&from[..end]).into_owned())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Element {
    pub name: String,
    pub index: u32,
    pub system_value: u32,
    /// 1 to 3: 32-bit unsigned, signed, float; 4 to 6: the same at 16 bits.
    pub component: u32,
    pub register: u32,
    pub mask: u8,
    /// 0 none, 1 `min16float`, 2 `min10float`, 4 `min16int`, 5 `min16uint`.
    pub min_precision: u32,
}

/// The rows of a signature part.
pub fn signature(part: &[u8]) -> Shaped<Vec<Element>> {
    let count = u32_at(part, 0)? as usize;
    if u32_at(part, 4)? != 8 {
        return Err("rows do not follow the header");
    }
    if count > part.len() / 32 {
        return Err("more rows than the part holds");
    }
    (0..count)
        .map(|i| {
            let at = 8 + 32 * i;
            Ok(Element {
                name: string_at(part, u32_at(part, at + 4)? as usize)?,
                index: u32_at(part, at + 8)?,
                system_value: u32_at(part, at + 12)?,
                component: u32_at(part, at + 16)?,
                register: u32_at(part, at + 20)?,
                mask: *part.get(at + 24).ok_or("truncated")?,
                min_precision: u32_at(part, at + 28)?,
            })
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Binding {
    /// 1 sampler, 2 constant buffer, 3 to 5 typed, raw and structured SRV,
    /// 6 to 9 the same UAVs and the structured one with a counter.
    pub ty: u32,
    pub space: u32,
    pub lower: u32,
    pub upper: u32,
    /// Resource kind and flags (1: 64-bit atomics), from record size 24.
    pub kind: Option<(u32, u32)>,
}

impl Binding {
    pub fn class(&self) -> Option<Class> {
        match self.ty {
            1 => Some(Class::Sampler),
            2 => Some(Class::Cbuffer),
            3..=5 => Some(Class::Srv),
            6..=9 => Some(Class::Uav),
            _ => None,
        }
    }
}

/// A signature element as `PSV0` lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PsvElement {
    pub name: String,
    pub rows: u8,
    pub start_row: u8,
    pub columns: u8,
    pub start_column: u8,
    /// `Arbitrary` 0, `Position` 3, `Target` 16...
    pub semantic: u8,
    /// As [`Element::component`].
    pub component: u8,
    /// 1 constant, 2 linear, 3 centroid, 4 and up the other modes.
    pub interpolation: u8,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Psv {
    pub info_size: u32,
    pub stage_data: [u8; 16],
    /// Minimum and maximum wave lanes (0 and `u32::MAX`: any).
    pub wave: (u32, u32),
    pub stage: Option<u8>,
    pub threads: Option<[u32; 3]>,
    pub entry: Option<String>,
    /// Size of a resource record (0 without resources).
    pub record_size: u32,
    pub resources: Vec<Binding>,
    /// Inputs, outputs, then patch constants or primitive outputs.
    pub elements: Vec<PsvElement>,
}

/// `PSV0` up to its signature elements. The dependency tables after them
/// are not read.
pub fn psv(part: &[u8]) -> Shaped<Psv> {
    let info_size = u32_at(part, 0)?;
    if info_size < 24 || !info_size.is_multiple_of(4) {
        return Err("runtime info of a size PC does not write");
    }
    let info = part.get(4..4 + info_size as usize).ok_or("truncated")?;
    let mut psv = Psv {
        info_size,
        stage_data: info[..16].try_into().expect("16 bytes"),
        wave: (u32_at(info, 16)?, u32_at(info, 20)?),
        ..Psv::default()
    };
    let mut at = 4 + info_size as usize;
    let count = u32_at(part, at)? as usize;
    at += 4;
    if count > 0 {
        let size = u32_at(part, at)? as usize;
        if size != 16 && size != 24 {
            return Err("resource records of a size PC does not write");
        }
        if count > part.len() / size {
            return Err("more resources than the part holds");
        }
        psv.record_size = size as u32;
        at += 4;
        for _ in 0..count {
            psv.resources.push(Binding {
                ty: u32_at(part, at)?,
                space: u32_at(part, at + 4)?,
                lower: u32_at(part, at + 8)?,
                upper: u32_at(part, at + 12)?,
                kind: if size == 24 {
                    Some((u32_at(part, at + 16)?, u32_at(part, at + 20)?))
                } else {
                    None
                },
            });
            at += size;
        }
    }
    if info_size < 36 {
        return Ok(psv);
    }
    psv.stage = Some(info[24]);
    if info_size >= 48 {
        psv.threads = Some([u32_at(info, 36)?, u32_at(info, 40)?, u32_at(info, 44)?]);
    }
    let size = u32_at(part, at)? as usize;
    let strings = part
        .get(at + 4..at + 4 + size)
        .ok_or("strings out of bounds")?;
    if info_size >= 52 {
        psv.entry = Some(string_at(strings, u32_at(info, 48)? as usize)?);
    }
    at += 4 + size;
    at += 4 + 4 * u32_at(part, at)? as usize;
    let elements: usize = info[28..31].iter().map(|&n| usize::from(n)).sum();
    if elements == 0 {
        return Ok(psv);
    }
    let size = u32_at(part, at)? as usize;
    if size < 16 {
        return Err("signature elements of a size PC does not write");
    }
    at += 4;
    for _ in 0..elements {
        let e = part.get(at..at + size).ok_or("truncated")?;
        psv.elements.push(PsvElement {
            name: string_at(strings, u32_at(e, 0)? as usize)?,
            rows: e[8],
            start_row: e[9],
            columns: e[10] & 0xF,
            start_column: e[10] >> 4 & 3,
            semantic: e[11],
            component: e[12],
            interpolation: e[13],
        });
        at += size;
    }
    Ok(psv)
}

impl Psv {
    /// What the stage data says for a shader of program kind `kind`.
    pub fn stage_facts(&self, kind: u16) -> String {
        let d = &self.stage_data;
        let word = |at: usize| u32::from_le_bytes(d[at..at + 4].try_into().expect("4 bytes"));
        let half = |at: usize| u16::from_le_bytes([d[at], d[at + 1]]);
        match kind {
            0 => format!("writes depth {}, runs per sample {}", d[0] != 0, d[1] != 0),
            1 => format!("writes position {}", d[0] != 0),
            13 => format!(
                "shared memory {} B, payload {} B, at most {} vertices and {} primitives",
                word(0),
                word(8),
                half(12),
                half(14)
            ),
            _ => String::new(),
        }
    }
}

/// The feature flags of `SFI0`, bit n at place n.
pub const FEATURES: [&str; 33] = [
    "doubles",
    "compute shaders plus raw and structured buffers",
    "UAVs at every stage",
    "64 UAVs",
    "minimum precision",
    "double extensions",
    "shader extensions",
    "level 9 comparison filtering",
    "tiled resources",
    "stencil reference",
    "inner coverage",
    "typed UAV load of additional formats",
    "raster-ordered views",
    "viewport and render-target array index from any stage",
    "wave operations",
    "64-bit integers",
    "view id",
    "barycentrics",
    "native 16-bit types",
    "shading rate",
    "ray tracing tier 1.1",
    "sampler feedback",
    "64-bit atomics on typed resources",
    "64-bit atomics on shared memory",
    "derivatives in mesh and amplification shaders",
    "resource descriptor heap indexing",
    "sampler descriptor heap indexing",
    "reserved (27)",
    "64-bit atomics on heap resources",
    "advanced texture operations",
    "writable MSAA textures",
    "sample compare with gradient or bias",
    "extended command information",
];

/// The names of the bits set in feature flags; a bit PC gives no name is
/// named by its number.
pub fn features(flags: u64) -> Vec<String> {
    (0..64)
        .filter(|bit| flags >> bit & 1 != 0)
        .map(|bit| {
            FEATURES
                .get(bit)
                .map_or(format!("bit {bit}"), |name| (*name).to_owned())
        })
        .collect()
}

/// The runs of four or more printable characters in bytes whose layout is
/// not known (`PRIV`, the compiler options).
pub fn strings(data: &[u8]) -> Vec<String> {
    data.split(|b| !(b.is_ascii_graphic() || *b == b' '))
        .filter(|run| run.len() >= 4)
        .map(|run| String::from_utf8_lossy(run).into_owned())
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Range {
    pub class: Class,
    /// `u32::MAX`: unbounded.
    pub count: u32,
    pub register: u32,
    pub space: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Parameter {
    Table(Vec<Range>),
    Constants {
        register: u32,
        space: u32,
        dwords: u32,
    },
    /// A root view: its class is never `Sampler`.
    View {
        class: Class,
        register: u32,
        space: u32,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RootSignature {
    pub version: u32,
    pub flags: u32,
    pub parameters: Vec<Parameter>,
    /// Register and space of each static sampler.
    pub static_samplers: Vec<(u32, u32)>,
}

fn range_class(raw: u32) -> Shaped<Class> {
    match raw {
        0 => Ok(Class::Srv),
        1 => Ok(Class::Uav),
        2 => Ok(Class::Cbuffer),
        3 => Ok(Class::Sampler),
        _ => Err("an unknown descriptor range type"),
    }
}

/// A serialized root signature (`RTS0`).
pub fn root_signature(part: &[u8]) -> Shaped<RootSignature> {
    let version = u32_at(part, 0)?;
    if !(1..=3).contains(&version) {
        return Err("an unknown root signature version");
    }
    let (count, at) = (u32_at(part, 4)? as usize, u32_at(part, 8)? as usize);
    let (samplers, samplers_at) = (u32_at(part, 12)? as usize, u32_at(part, 16)? as usize);
    if count > part.len() / 12 || samplers > part.len() / 52 {
        return Err("more entries than the part holds");
    }
    let mut out = RootSignature {
        version,
        flags: u32_at(part, 20)?,
        ..RootSignature::default()
    };
    for i in 0..count {
        let p = at + 12 * i;
        let payload = u32_at(part, p + 8)? as usize;
        out.parameters.push(match u32_at(part, p)? {
            0 => {
                let (ranges, first) = (
                    u32_at(part, payload)? as usize,
                    u32_at(part, payload + 4)? as usize,
                );
                let size = if version == 1 { 20 } else { 24 };
                if ranges > part.len() / size {
                    return Err("more ranges than the part holds");
                }
                let range = |r: usize| {
                    let at = first + size * r;
                    Ok(Range {
                        class: range_class(u32_at(part, at)?)?,
                        count: u32_at(part, at + 4)?,
                        register: u32_at(part, at + 8)?,
                        space: u32_at(part, at + 12)?,
                    })
                };
                Parameter::Table((0..ranges).map(range).collect::<Shaped<_>>()?)
            }
            1 => Parameter::Constants {
                register: u32_at(part, payload)?,
                space: u32_at(part, payload + 4)?,
                dwords: u32_at(part, payload + 8)?,
            },
            ty @ 2..=4 => Parameter::View {
                class: [Class::Cbuffer, Class::Srv, Class::Uav][ty as usize - 2],
                register: u32_at(part, payload)?,
                space: u32_at(part, payload + 4)?,
            },
            _ => return Err("an unknown root parameter type"),
        });
    }
    let size = if version == 3 { 56 } else { 52 };
    for i in 0..samplers {
        let s = samplers_at + size * i;
        out.static_samplers
            .push((u32_at(part, s + 40)?, u32_at(part, s + 44)?));
    }
    Ok(out)
}

impl RootSignature {
    /// Whether every register of `r` is bound by a parameter or a static sampler.
    pub fn covers(&self, r: &Resource) -> bool {
        let within = |class, register: u32, space, count: u32| {
            let end = u64::from(register) + u64::from(count);
            let wanted = u64::from(r.lower) + u64::from(r.range.min(u32::MAX - r.lower));
            class == r.class
                && space == r.space
                && register <= r.lower
                && (count == u32::MAX || wanted <= end)
        };
        let by_parameter = self.parameters.iter().any(|p| match p {
            Parameter::Table(ranges) => ranges
                .iter()
                .any(|g| within(g.class, g.register, g.space, g.count)),
            Parameter::Constants {
                register, space, ..
            } => within(Class::Cbuffer, *register, *space, 1),
            Parameter::View {
                class,
                register,
                space,
            } => within(*class, *register, *space, 1),
        });
        let by_sampler = || {
            self.static_samplers
                .iter()
                .any(|&(register, space)| within(Class::Sampler, register, space, 1))
        };
        by_parameter || by_sampler()
    }
}

#[cfg(test)]
pub(crate) mod testing {
    pub(crate) fn words(words: &[u32]) -> Vec<u8> {
        words.iter().flat_map(|w| w.to_le_bytes()).collect()
    }

    /// A signature part of rows (name, system value, component type,
    /// register, mask, minimum precision).
    pub(crate) fn signature(rows: &[(&str, u32, u32, u32, u8, u32)]) -> Vec<u8> {
        let mut out = words(&[rows.len() as u32, 8]);
        let mut names = Vec::new();
        for &(name, system, component, register, mask, precision) in rows {
            let at = (8 + 32 * rows.len() + names.len()) as u32;
            names.extend(name.bytes().chain([0]));
            out.extend(words(&[
                0,
                at,
                0,
                system,
                component,
                register,
                u32::from(mask),
                precision,
            ]));
        }
        out.extend(names);
        out.resize(out.len().next_multiple_of(4), 0);
        out
    }

    /// `PSV0` with info size 52 for program kind `stage`: its stage data,
    /// entry name, resource records of 24 bytes (type, space, lower,
    /// upper, kind, flags) and one input element per name in `inputs`
    /// (a float row of four columns, interpolated linearly).
    pub(crate) fn psv(
        stage: u8,
        stage_data: [u8; 16],
        entry: &str,
        resources: &[[u32; 6]],
        inputs: &[&str],
    ) -> Vec<u8> {
        let mut strings = vec![0u8];
        let mut offset = |name: &str| {
            let at = strings.len() as u32;
            strings.extend(name.bytes().chain([0]));
            at
        };
        let entry = offset(entry);
        let names: Vec<u32> = inputs.iter().map(|name| offset(name)).collect();
        strings.resize(strings.len().next_multiple_of(4), 0);
        let mut out = words(&[52]);
        out.extend(stage_data);
        out.extend(words(&[0, u32::MAX]));
        out.extend([stage, 0, 0, 0, inputs.len() as u8, 0, 0, 0, 0, 0, 0, 0]);
        out.extend(words(&[0, 0, 0, entry]));
        out.extend(words(&[resources.len() as u32]));
        if !resources.is_empty() {
            out.extend(words(&[24]));
        }
        for r in resources {
            out.extend(words(r));
        }
        out.extend(words(&[strings.len() as u32]));
        out.extend(strings);
        out.extend(words(&[1, 0]));
        if !inputs.is_empty() {
            out.extend(words(&[16]));
        }
        for (row, name) in names.into_iter().enumerate() {
            out.extend(words(&[name, 0]));
            out.extend([1, row as u8, 4, 0, 3, 2, 0, 0]);
        }
        out
    }

    /// A version 1.1 root signature of one descriptor table per range
    /// (class as `RTS0` numbers it, count, register, space).
    pub(crate) fn root_tables(ranges: &[[u32; 4]], flags: u32) -> Vec<u8> {
        let count = ranges.len() as u32;
        let tables = 24 + 12 * count;
        let first = tables + 8 * count;
        let mut out = words(&[2, count, 24, 0, first + 24 * count, flags]);
        for i in 0..count {
            out.extend(words(&[0, 0, tables + 8 * i]));
        }
        for i in 0..count {
            out.extend(words(&[1, first + 24 * i]));
        }
        for &[class, count, register, space] in ranges {
            out.extend(words(&[class, count, register, space, 0, u32::MAX]));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::testing::words;
    use super::*;

    fn resource(class: Class, space: u32, lower: u32, range: u32) -> Resource {
        Resource {
            class,
            name: String::new(),
            ty: String::new(),
            space,
            lower,
            range,
            kind: 0,
            cbuffer_bytes: None,
            element: None,
            stride: None,
        }
    }

    #[test]
    fn signature_rows() {
        let part = testing::signature(&[
            ("SV_Position", 1, 3, 0, 0xF, 0),
            ("TEXCOORD", 0, 6, 1, 0x3, 1),
        ]);
        let rows = signature(&part).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(
            (rows[0].name.as_str(), rows[0].system_value, rows[0].mask),
            ("SV_Position", 1, 0xF)
        );
        let texcoord = Element {
            name: "TEXCOORD".into(),
            index: 0,
            system_value: 0,
            component: 6,
            register: 1,
            mask: 3,
            min_precision: 1,
        };
        assert_eq!(rows[1], texcoord);
        assert!(signature(&part[..40]).is_err());
        assert_eq!(signature(&part[..32]), Err("more rows than the part holds"));
        assert_eq!(
            signature(&words(&[1, 12])),
            Err("rows do not follow the header")
        );
        assert_eq!(
            signature(&words(&[9, 8])),
            Err("more rows than the part holds")
        );
    }

    #[test]
    fn psv_info_bindings_entry_and_elements() {
        let mut stage_data = [0; 16];
        (stage_data[0], stage_data[1]) = (1, 0);
        let resources = [[2, 0, 0, 0, 13, 0], [5, 1, 4, 7, 12, 1]];
        let part = testing::psv(
            0,
            stage_data,
            "PS_Main",
            &resources,
            &["SV_Position", "TEXCOORD"],
        );
        let p = psv(&part).unwrap();
        assert_eq!(
            (p.info_size, p.wave, p.stage, p.record_size),
            (52, (0, u32::MAX), Some(0), 24)
        );
        assert_eq!(p.threads, Some([0, 0, 0]));
        assert_eq!(p.entry.as_deref(), Some("PS_Main"));
        assert_eq!(p.stage_facts(0), "writes depth true, runs per sample false");
        let cbuffer = Binding {
            ty: 2,
            space: 0,
            lower: 0,
            upper: 0,
            kind: Some((13, 0)),
        };
        let structured = Binding {
            ty: 5,
            space: 1,
            lower: 4,
            upper: 7,
            kind: Some((12, 1)),
        };
        assert_eq!(p.resources, vec![cbuffer, structured]);
        assert_eq!(
            (cbuffer.class(), structured.class()),
            (Some(Class::Cbuffer), Some(Class::Srv))
        );
        let texcoord = PsvElement {
            name: "TEXCOORD".into(),
            rows: 1,
            start_row: 1,
            columns: 4,
            start_column: 0,
            semantic: 0,
            component: 3,
            interpolation: 2,
        };
        assert_eq!(p.elements.len(), 2);
        assert_eq!(p.elements[1], texcoord);
        assert_eq!(psv(&part[..part.len() - 4]), Err("truncated"));
    }

    #[test]
    fn psv_of_the_first_version_and_sizes_pc_does_not_write() {
        // Info size 24: no stage, 16-byte records, nothing after them.
        let mut old = words(&[24]);
        old.extend(words(&[0, 0, 0, 0, 32, 64, 1, 16, 1, 0, 2, 2]));
        let old = psv(&old).unwrap();
        assert_eq!((old.stage, old.threads, old.wave), (None, None, (32, 64)));
        assert_eq!(
            old.resources,
            vec![Binding {
                ty: 1,
                space: 0,
                lower: 2,
                upper: 2,
                kind: None
            }]
        );
        assert_eq!(
            psv(&words(&[20, 0])),
            Err("runtime info of a size PC does not write")
        );
        let mut odd = words(&[24]);
        odd.extend(words(&[0, 0, 0, 0, 0, 0, 1, 20]));
        assert_eq!(
            psv(&odd),
            Err("resource records of a size PC does not write")
        );
    }

    #[test]
    fn feature_names_and_strings() {
        assert_eq!(
            features(1 << 14 | 1 << 18),
            vec!["wave operations", "native 16-bit types"]
        );
        assert_eq!(features(1 << 40), vec!["bit 40"]);
        assert_eq!(
            strings(b"\x01\x02-O3 -Zi\0ab\0PS_Main\xff"),
            vec!["-O3 -Zi", "PS_Main"]
        );
    }

    #[test]
    fn root_tables_cover_their_ranges() {
        let blob = testing::root_tables(&[[2, 1, 0, 0], [0, u32::MAX, 4, 1], [3, 3, 2, 0]], 0x400);
        let root = root_signature(&blob).unwrap();
        assert_eq!(
            (root.version, root.flags, root.parameters.len()),
            (2, 0x400, 3)
        );
        let unbounded = Range {
            class: Class::Srv,
            count: u32::MAX,
            register: 4,
            space: 1,
        };
        assert_eq!(root.parameters[1], Parameter::Table(vec![unbounded]));
        assert!(root.covers(&resource(Class::Cbuffer, 0, 0, 1)));
        assert!(root.covers(&resource(Class::Srv, 1, 900, 50)));
        assert!(root.covers(&resource(Class::Srv, 1, 4, u32::MAX)));
        assert!(root.covers(&resource(Class::Sampler, 0, 2, 3)));
        assert!(!root.covers(&resource(Class::Uav, 0, 0, 1)));
        assert!(!root.covers(&resource(Class::Cbuffer, 0, 1, 1)));
        assert!(!root.covers(&resource(Class::Sampler, 0, 2, 4)));
    }

    #[test]
    fn root_views_constants_and_static_samplers() {
        // Version 1.0: a root SRV t3, root constants b0 space 2, a static sampler s1.
        let mut blob = words(&[1, 2, 24, 1, 68, 0]);
        blob.extend(words(&[3, 0, 48, 1, 0, 56]));
        blob.extend(words(&[3, 0]));
        blob.extend(words(&[0, 2, 4]));
        let mut sampler = [0u32; 13];
        (sampler[10], sampler[11]) = (1, 0);
        blob.extend(words(&sampler));
        let root = root_signature(&blob).unwrap();
        let view = Parameter::View {
            class: Class::Srv,
            register: 3,
            space: 0,
        };
        let constants = Parameter::Constants {
            register: 0,
            space: 2,
            dwords: 4,
        };
        assert_eq!(root.parameters, vec![view, constants]);
        assert_eq!(root.static_samplers, vec![(1, 0)]);
        assert!(root.covers(&resource(Class::Srv, 0, 3, 1)));
        assert!(root.covers(&resource(Class::Cbuffer, 2, 0, 1)));
        assert!(root.covers(&resource(Class::Sampler, 0, 1, 1)));
        assert!(!root.covers(&resource(Class::Srv, 0, 3, 2)));
        assert_eq!(
            root_signature(&words(&[7, 0, 24, 0, 24, 0])),
            Err("an unknown root signature version")
        );
        assert_eq!(root_signature(&blob[..60]), Err("truncated"));
    }
}

//! What a DXIL module says of its shader in its `dx.*` named metadata
//! (layouts from the DirectXShaderCompiler's `DxilMetadataHelper`):
//!
//! ```text
//! dx.version      {major, minor}        dx.valver  {major, minor}
//! dx.shaderModel  {"ps", major, minor}
//! dx.resources    {srvs, uavs, cbuffers, samplers}, each a list of
//!                 {id, symbol, name, space, lower bound, range size, ...}:
//!                 srv      kind, sample count, tags
//!                 uav      kind, globally coherent, counter, rov, tags
//!                 cbuffer  size in bytes, tags
//!                 sampler  sampler kind, tags
//!                 tags: 0 element type of a typed buffer, 1 stride of a
//!                 structured one
//! dx.entryPoints  {function, name, signatures, resources, properties};
//!                 properties are tag, value pairs: 0 shader flags,
//!                 4 thread-group size, 11 wave size, 23 its range
//! ```
//!
//! Read leniently: what is missing or shaped otherwise is left out.

use crate::module::{Metadata, Module};

/// Entry property tags PC DXIL defines (`ShaderFlags` to `RangedWaveSize`).
pub const ENTRY_TAGS: std::ops::RangeInclusive<u32> = 0..=23;
/// Shader flag bits PC DXIL defines; bit 36 is reserved there.
pub const SHADER_FLAGS: u64 = ((1 << 42) - 1) & !(1 << 36);
pub const FLAG_EARLY_DEPTH_STENCIL: u64 = 1 << 3;
/// `min16float` and the like, kept at 32 bits unless the next is set.
pub const FLAG_LOW_PRECISION: u64 = 1 << 5;
pub const FLAG_WAVE_OPS: u64 = 1 << 19;
/// 16-bit types are real 16-bit values (`-enable-16bit-types`).
pub const FLAG_NATIVE_LOW_PRECISION: u64 = 1 << 23;
pub const FLAG_RESOURCE_HEAP: u64 = 1 << 30;
pub const FLAG_SAMPLER_HEAP: u64 = 1 << 31;
/// Resource kinds up to `FeedbackTexture2DArray`.
pub const RESOURCE_KINDS: u32 = 18;
pub const KIND_CBUFFER: u32 = 13;
pub const KIND_SAMPLER: u32 = 14;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Class {
    Srv,
    Uav,
    Cbuffer,
    Sampler,
}

impl Class {
    /// The register letter.
    pub fn letter(self) -> char {
        match self {
            Class::Srv => 't',
            Class::Uav => 'u',
            Class::Cbuffer => 'b',
            Class::Sampler => 's',
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resource {
    pub class: Class,
    pub name: String,
    /// The HLSL type, as the symbol's struct is named.
    pub ty: String,
    pub space: u32,
    pub lower: u32,
    /// Registers from `lower`; `u32::MAX` for an unbounded array.
    pub range: u32,
    /// Resource kind (`Texture2D` 2, `RawBuffer` 11, `StructuredBuffer` 12...).
    pub kind: u32,
    pub cbuffer_bytes: Option<u32>,
    /// Component type of a typed resource (`F16` 8, `F32` 9, `UNormF32` 14...).
    pub element: Option<u32>,
    pub stride: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub flags: u64,
    pub threads: Option<[u32; 3]>,
    /// Minimum and maximum lanes of a wave.
    pub wave: Option<(u32, u32)>,
    /// Every property tag present.
    pub tags: Vec<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Facts {
    pub version: Option<(u32, u32)>,
    pub validator: Option<(u32, u32)>,
    /// Stage and shader model: `("cs", 6, 6)`.
    pub model: Option<(String, u32, u32)>,
    pub resources: Vec<Resource>,
    pub entries: Vec<Entry>,
}

pub fn facts(m: &Module) -> Facts {
    let first = |name| m.named(name).and_then(|nodes| m.node(*nodes.first()?));
    let pair = |name| {
        let ops = first(name)?;
        Some((m.int(*ops.first()?)? as u32, m.int(*ops.get(1)?)? as u32))
    };
    let model = first("dx.shaderModel").and_then(|ops| {
        let stage = m.string(*ops.first()?)?.to_owned();
        Some((
            stage,
            m.int(*ops.get(1)?)? as u32,
            m.int(*ops.get(2)?)? as u32,
        ))
    });
    let mut resources = Vec::new();
    let classes = [Class::Srv, Class::Uav, Class::Cbuffer, Class::Sampler];
    for (class, &list) in classes
        .into_iter()
        .zip(first("dx.resources").unwrap_or_default())
    {
        let records = list.and_then(|id| m.node(id)).unwrap_or_default();
        resources.extend(
            records
                .iter()
                .filter_map(|&r| resource(m, class, m.node(r?)?)),
        );
    }
    let entries = m.named("dx.entryPoints").unwrap_or_default();
    Facts {
        version: pair("dx.version"),
        validator: pair("dx.valver"),
        model,
        resources,
        entries: entries
            .iter()
            .filter_map(|&e| entry(m, m.node(e)?))
            .collect(),
    }
}

fn resource(m: &Module, class: Class, ops: &[Option<u32>]) -> Option<Resource> {
    let int = |at: usize| m.int(*ops.get(at)?).map(|v| v as u32);
    let symbol = ops
        .get(1)
        .copied()
        .flatten()
        .and_then(|id| m.metadata.get(id as usize));
    let ty = match symbol {
        Some(Metadata::Value { ty, .. }) => m.struct_name(*ty).unwrap_or_default().to_owned(),
        _ => String::new(),
    };
    let (kind, tags) = match class {
        Class::Srv => (int(6)?, 8),
        Class::Uav => (int(6)?, 10),
        Class::Cbuffer => (KIND_CBUFFER, 7),
        Class::Sampler => (KIND_SAMPLER, 7),
    };
    let tags = ops
        .get(tags)
        .copied()
        .flatten()
        .and_then(|id| m.node(id))
        .unwrap_or_default();
    let tag = |wanted: i64| {
        let pair = tags
            .chunks_exact(2)
            .find(|pair| m.int(pair[0]) == Some(wanted))?;
        m.int(pair[1]).map(|v| v as u32)
    };
    Some(Resource {
        class,
        name: m.string(*ops.get(2)?).unwrap_or_default().to_owned(),
        ty,
        space: int(3)?,
        lower: int(4)?,
        range: int(5)?,
        kind,
        cbuffer_bytes: (class == Class::Cbuffer).then(|| int(6)).flatten(),
        element: tag(0),
        stride: tag(1),
    })
}

fn entry(m: &Module, ops: &[Option<u32>]) -> Option<Entry> {
    let mut e = Entry {
        name: m.string(*ops.get(1)?).unwrap_or_default().to_owned(),
        ..Entry::default()
    };
    let properties = ops
        .get(4)
        .copied()
        .flatten()
        .and_then(|id| m.node(id))
        .unwrap_or_default();
    for pair in properties.chunks_exact(2) {
        let Some(tag) = m.int(pair[0]) else { continue };
        e.tags.push(tag as u32);
        let ints = |n: usize| -> Option<Vec<u32>> {
            let ops = m.node(pair[1]?)?;
            ops.get(..n)?
                .iter()
                .map(|&op| m.int(op).map(|v| v as u32))
                .collect()
        };
        match tag {
            0 => e.flags = m.int(pair[1]).unwrap_or(0) as u64,
            4 => e.threads = ints(3).map(|t| [t[0], t[1], t[2]]),
            11 => e.wave = ints(1).map(|w| (w[0], w[0])),
            23 => e.wave = ints(2).map(|w| (w[0], w[1])),
            _ => {}
        }
    }
    Some(e)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::module::testing::{Md, Shader};

    #[test]
    fn versions_resources_and_entry_properties() {
        let mut s = Shader::new();
        let tags = s.node(&[Md::Int(1), Md::Int(24)]);
        let srv = s.node(&[
            Md::Int(0),
            Md::Null,
            Md::Str("lights"),
            Md::Int(2),
            Md::Int(5),
            Md::Int(-1),
            Md::Int(12),
            Md::Int(0),
            Md::Node(tags),
        ]);
        let cb = s.node(&[
            Md::Int(0),
            Md::Null,
            Md::Str("globals"),
            Md::Int(0),
            Md::Int(1),
            Md::Int(1),
            Md::Int(256),
            Md::Null,
        ]);
        let (srvs, cbs) = (s.node(&[Md::Node(srv)]), s.node(&[Md::Node(cb)]));
        let all = s.node(&[Md::Node(srvs), Md::Null, Md::Node(cbs), Md::Null]);
        let threads = s.node(&[Md::Int(8), Md::Int(8), Md::Int(1)]);
        let wave = s.node(&[Md::Int(32)]);
        let flags = (FLAG_WAVE_OPS | FLAG_NATIVE_LOW_PRECISION) as i64;
        let properties = [
            Md::Int(0),
            Md::Int(flags),
            Md::Int(4),
            Md::Node(threads),
            Md::Int(11),
            Md::Node(wave),
        ];
        s.dx("cs", (6, 6), Md::Node(all), &properties);
        let f = facts(&crate::module::parse(&s.write()).unwrap());
        assert_eq!(f.version, Some((1, 6)));
        assert_eq!(f.validator, Some((1, 6)));
        assert_eq!(f.model, Some(("cs".into(), 6, 6)));
        let lights = Resource {
            class: Class::Srv,
            name: "lights".into(),
            ty: String::new(),
            space: 2,
            lower: 5,
            range: u32::MAX,
            kind: 12,
            cbuffer_bytes: None,
            element: None,
            stride: Some(24),
        };
        let globals = Resource {
            class: Class::Cbuffer,
            name: "globals".into(),
            space: 0,
            lower: 1,
            range: 1,
            kind: KIND_CBUFFER,
            cbuffer_bytes: Some(256),
            stride: None,
            ..lights.clone()
        };
        assert_eq!(f.resources, vec![lights, globals]);
        let entry = Entry {
            name: "main".into(),
            flags: flags as u64,
            threads: Some([8, 8, 1]),
            wave: Some((32, 32)),
            tags: vec![0, 4, 11],
        };
        assert_eq!(f.entries, vec![entry]);
    }

    #[test]
    fn a_module_without_metadata_has_no_facts() {
        let f = facts(&crate::module::parse(&Shader::new().write()).unwrap());
        assert_eq!(f, Facts::default());
    }
}

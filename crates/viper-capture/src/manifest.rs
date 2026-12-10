//! The manifest of a package: what the program is, how it was translated, the root
//! signature and its arguments, the descriptor heaps, every resource with its first
//! contents, the dispatch (`viper.dispatch/1`) or the draw (`viper.draw/1`,
//! [`crate::draw`]), and the outputs' expected hashes. Resources are named by their place
//! in `resources`, blobs by their BLAKE3 in hex.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::draw::Draw;

pub const SCHEMA: &str = "viper.dispatch/1";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub schema: String,
    pub program: Program,
    pub translation: Translation,
    pub root: RootLayout,
    pub resources: Vec<Resource>,
    pub heap: ViewHeap,
    pub samplers: SamplerHeap,
    /// One per root parameter, in order.
    pub arguments: Vec<Argument>,
    /// The thread groups of a dispatch (`viper.dispatch/1`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dispatch: Option<[u32; 3]>,
    /// The state and call of a draw (`viper.draw/1`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draw: Option<Draw>,
    pub outputs: Vec<Output>,
    /// Where it was captured (frame, submission, adapter, driver, commit...): free text.
    #[serde(default)]
    pub capture: BTreeMap<String, String>,
}

impl Manifest {
    /// The dispatches or draws of the program in the frame it was captured in, as the
    /// capture counted them.
    pub fn calls_in_frame(&self) -> Option<f64> {
        let key = if self.draw.is_some() {
            "draws_in_frame"
        } else {
            "dispatches_in_frame"
        };
        self.capture.get(key)?.parse().ok()
    }

    /// Whether the dispatch was an indirect one, its groups read from its record at the
    /// dispatch: replayed through an indirect execution of a record of them.
    pub fn indirect(&self) -> bool {
        self.capture.get("indirect").is_some_and(|v| v == "true")
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Program {
    /// The console program's hash, as the layer names it.
    pub hash: String,
    /// `compute` for a dispatch; `vertex` or `pixel` for a draw, the stage its variants
    /// replace.
    pub stage: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Translation {
    /// The translator's settings as `larp_shader::emit::Options::settings` names them.
    pub settings: BTreeMap<String, String>,
    /// `Options::digest` of those settings.
    pub settings_digest: String,
    /// `larp_shader::SOURCES`: the translator's source digest.
    pub translator: String,
    /// Built with the `diagnostics` feature (it changes some translations).
    pub diagnostics: bool,
    /// The digest of the host interface the translation declares (user data, root views,
    /// samplers): a retranslation that keeps the bindings keeps it.
    pub interface: Option<String>,
    /// The host DXIL dispatched.
    pub dxil: String,
    /// The console program, for retranslation (absent in packages made from DXIL alone).
    pub console: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RootLayout {
    /// `D3D12_ROOT_SIGNATURE_FLAGS`.
    pub flags: u32,
    pub parameters: Vec<Parameter>,
    pub static_samplers: Vec<StaticSampler>,
    /// The `D3D12_SHADER_VISIBILITY` of each parameter, then of each static sampler; empty
    /// when all are visible to every stage (a dispatch's).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub visibility: Vec<u32>,
}

impl RootLayout {
    /// The visibility of parameter `i`, then of static sampler `i - parameters`.
    pub fn visibility_of(&self, i: usize) -> u32 {
        self.visibility.get(i).copied().unwrap_or(0)
    }
}

/// A root parameter; `flags` are `D3D12_ROOT_DESCRIPTOR_FLAGS`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Parameter {
    Constants {
        register: u32,
        space: u32,
        count: u32,
    },
    Cbv {
        register: u32,
        space: u32,
        flags: u32,
    },
    Srv {
        register: u32,
        space: u32,
        flags: u32,
    },
    Uav {
        register: u32,
        space: u32,
        flags: u32,
    },
    Table {
        ranges: Vec<Range>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RangeKind {
    Srv,
    Uav,
    Cbv,
    Sampler,
}

/// A descriptor range; `flags` are `D3D12_DESCRIPTOR_RANGE_FLAGS`, `offset` the
/// descriptors from the table's start.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Range {
    pub kind: RangeKind,
    pub register: u32,
    pub space: u32,
    pub count: u32,
    pub offset: u32,
    pub flags: u32,
}

/// A `D3D12_STATIC_SAMPLER_DESC`, its enumerations as numbers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StaticSampler {
    pub register: u32,
    pub space: u32,
    pub filter: u32,
    pub address: [u32; 3],
    pub mip_lod_bias: f32,
    pub max_anisotropy: u32,
    pub comparison: u32,
    pub border: u32,
    pub min_lod: f32,
    pub max_lod: f32,
}

/// A `D3D12_SAMPLER_DESC` in a sampler heap.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sampler {
    pub filter: u32,
    pub address: [u32; 3],
    pub mip_lod_bias: f32,
    pub max_anisotropy: u32,
    pub comparison: u32,
    pub border: [f32; 4],
    pub min_lod: f32,
    pub max_lod: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Resource {
    /// `bytes` long; the ranges captured, each with its blob (none: zeros). What lies
    /// outside them is zeros.
    Buffer {
        bytes: u64,
        uav: bool,
        ranges: Vec<Span>,
    },
    /// `format` a `DXGI_FORMAT`; `layers` the array size (the depth of a 3D texture);
    /// one subresource per mip, layer and plane in D3D12's order (mip first, plane last):
    /// two planes for a depth format with stencil.
    Texture {
        dimension: TextureDimension,
        format: u32,
        width: u64,
        height: u32,
        layers: u32,
        mips: u32,
        #[serde(default = "one", skip_serializing_if = "is_one")]
        planes: u32,
        uav: bool,
        subresources: Vec<Subresource>,
    },
}

fn one() -> u32 {
    1
}

fn is_one(n: &u32) -> bool {
    *n == 1
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TextureDimension {
    #[serde(rename = "1d")]
    One,
    #[serde(rename = "2d")]
    Two,
    #[serde(rename = "3d")]
    Three,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Span {
    pub offset: u64,
    pub bytes: u64,
    pub blob: Option<String>,
}

/// A subresource's texels, row after row with no padding: `rows` rows of `row_bytes`,
/// `slices` times (the depth of a 3D mip).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Subresource {
    pub row_bytes: u32,
    pub rows: u32,
    pub slices: u32,
    pub blob: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ViewHeap {
    pub size: u32,
    pub views: Vec<HeapView>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeapView {
    pub slot: u32,
    pub view: View,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SamplerHeap {
    pub size: u32,
    pub samplers: Vec<HeapSampler>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeapSampler {
    pub slot: u32,
    pub sampler: Sampler,
}

/// The dimension of a view: `D3D12_SRV_DIMENSION` or `D3D12_UAV_DIMENSION` by name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ViewDimension {
    Buffer,
    #[serde(rename = "1d")]
    One,
    #[serde(rename = "1d-array")]
    OneArray,
    #[serde(rename = "2d")]
    Two,
    #[serde(rename = "2d-array")]
    TwoArray,
    #[serde(rename = "3d")]
    Three,
    Cube,
    CubeArray,
}

/// A descriptor of the view heap. Buffer views count `elements` of `stride` bytes
/// (structured), of 4 bytes (`raw`) or of their format's size (typed).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum View {
    Cbv {
        resource: u32,
        offset: u64,
        bytes: u32,
    },
    SrvBuffer {
        resource: u32,
        format: u32,
        first: u64,
        elements: u32,
        stride: u32,
        raw: bool,
    },
    UavBuffer {
        resource: u32,
        format: u32,
        first: u64,
        elements: u32,
        stride: u32,
        raw: bool,
    },
    /// `mips` and `slices`: first and count; `mapping` the 4-component mapping.
    SrvTexture {
        resource: u32,
        format: u32,
        dimension: ViewDimension,
        mapping: u32,
        mips: [u32; 2],
        slices: [u32; 2],
        plane: u32,
        min_lod: f32,
    },
    /// `slices`: first and count (first depth slice and depth of a 3D view).
    UavTexture {
        resource: u32,
        format: u32,
        dimension: ViewDimension,
        mip: u32,
        slices: [u32; 2],
        plane: u32,
    },
    NullCbv,
    NullSrv {
        dimension: ViewDimension,
        format: u32,
        raw: bool,
    },
    NullUav {
        dimension: ViewDimension,
        format: u32,
        raw: bool,
    },
}

impl View {
    pub fn resource(&self) -> Option<u32> {
        match *self {
            View::Cbv { resource, .. }
            | View::SrvBuffer { resource, .. }
            | View::UavBuffer { resource, .. }
            | View::SrvTexture { resource, .. }
            | View::UavTexture { resource, .. } => Some(resource),
            View::NullCbv | View::NullSrv { .. } | View::NullUav { .. } => None,
        }
    }

    pub fn writes(&self) -> bool {
        matches!(self, View::UavBuffer { .. } | View::UavTexture { .. })
    }

    /// A buffer view's bytes per element and first byte and length; none for other views
    /// and for typed views of a format of no plain size.
    pub fn buffer_bytes(&self) -> Option<(u64, u64, u64)> {
        match *self {
            View::Cbv { offset, bytes, .. } => Some((1, offset, u64::from(bytes))),
            View::SrvBuffer {
                format,
                first,
                elements,
                stride,
                raw,
                ..
            }
            | View::UavBuffer {
                format,
                first,
                elements,
                stride,
                raw,
                ..
            } => {
                let element = match (raw, stride) {
                    (true, _) => 4,
                    (false, 0) => crate::check::format_bytes(format)?,
                    (false, stride) => u64::from(stride),
                };
                Some((element, first * element, u64::from(elements) * element))
            }
            _ => None,
        }
    }

    /// The same view of a buffer that begins `base` bytes later; none if `base` is not a
    /// whole number of its elements, or lies past its first byte.
    pub fn rebased(&self, base: u64) -> Option<View> {
        let (element, start, _) = self.buffer_bytes()?;
        if !base.is_multiple_of(element) || base > start {
            return None;
        }
        let mut view = self.clone();
        match &mut view {
            View::Cbv { offset, .. } => *offset -= base,
            View::SrvBuffer { first, .. } | View::UavBuffer { first, .. } => {
                *first -= base / element
            }
            _ => return None,
        }
        Some(view)
    }
}

fn gcd(a: u64, b: u64) -> u64 {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// Where a buffer's capture begins: the last 64 KiB boundary at or before `start` that is
/// also a whole number of each of `elements` bytes, so that every view keeps whole
/// elements and its alignment once its offsets are moved back by it.
pub fn capture_base(start: u64, elements: &[u64]) -> u64 {
    let step = elements
        .iter()
        .filter(|&&e| e > 0)
        .fold(1u64 << 16, |l, &e| l / gcd(l, e) * e);
    start - start % step
}

/// `extents` (first byte, length) as the fewest ranges in order that cover them.
pub fn merge(mut extents: Vec<(u64, u64)>) -> Vec<(u64, u64)> {
    extents.retain(|e| e.1 > 0);
    extents.sort_unstable();
    let mut all: Vec<(u64, u64)> = Vec::new();
    for (start, len) in extents {
        match all.last_mut() {
            Some(last) if start <= last.0 + last.1 => last.1 = last.1.max(start + len - last.0),
            _ => all.push((start, len)),
        }
    }
    all
}

/// A root parameter's argument: constants, a root view (none: a null address), or a
/// table by the heap slot of its first descriptor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub enum Argument {
    Constants(Vec<u32>),
    View { resource: Option<u32>, offset: u64 },
    Table(u32),
}

/// A resource the dispatch or draw may write, and the BLAKE3 of its bytes after the
/// capture's ([`crate::output_hash`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Output {
    pub resource: u32,
    pub hash: String,
}

impl Resource {
    pub fn uav(&self) -> bool {
        match *self {
            Resource::Buffer { uav, .. } | Resource::Texture { uav, .. } => uav,
        }
    }

    pub fn is_buffer(&self) -> bool {
        matches!(self, Resource::Buffer { .. })
    }

    /// The blobs it names.
    pub fn blobs(&self) -> Vec<&str> {
        match self {
            Resource::Buffer { ranges, .. } => {
                ranges.iter().filter_map(|s| s.blob.as_deref()).collect()
            }
            Resource::Texture { subresources, .. } => subresources
                .iter()
                .filter_map(|s| s.blob.as_deref())
                .collect(),
        }
    }
}

impl Subresource {
    pub fn bytes(&self) -> u64 {
        u64::from(self.row_bytes) * u64::from(self.rows) * u64::from(self.slices)
    }
}

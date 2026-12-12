//! What a `viper.draw/1` manifest holds beside a dispatch's: the stage drawn with the
//! program under test, the pipeline's fixed-function state, what the input assembler
//! reads, the targets, and the call. D3D12's enumerations are kept as their numbers.

use serde::{Deserialize, Serialize};

use crate::manifest::{Manifest, Resource, ViewDimension};

pub const DRAW_SCHEMA: &str = "viper.draw/1";

/// `D3D12_DSV_FLAG_READ_ONLY_DEPTH` and `_STENCIL`.
pub const READ_ONLY_DEPTH: u32 = 0x1;
pub const READ_ONLY_STENCIL: u32 = 0x2;

const R16_UINT: u32 = 57;
const R32_UINT: u32 = 42;
const MOST_TARGETS: usize = 8;
const MOST_VIEWPORTS: usize = 16;
const MOST_SLOTS: u32 = 32;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Draw {
    /// The other stage of the pipeline, as captured and never a variant; none for a vertex
    /// program drawn with no pixel stage.
    pub partner: Option<Partner>,
    pub state: GraphicsState,
    /// The primitive topology set on the list (`D3D_PRIMITIVE_TOPOLOGY`).
    pub topology: u32,
    pub vertex_buffers: Vec<VertexBuffer>,
    pub index_buffer: Option<IndexBuffer>,
    /// The render target views, slot by slot.
    pub targets: Vec<Target>,
    pub depth: Option<DepthTarget>,
    pub viewports: Vec<Viewport>,
    /// Left, top, right, bottom.
    pub scissors: Vec<[i32; 4]>,
    pub blend_factor: [f32; 4],
    pub stencil_ref: u32,
    pub call: Call,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Partner {
    pub hash: String,
    /// `vertex` or `pixel`: the stage the program under test is not.
    pub stage: String,
    pub dxil: String,
    pub console: Option<String>,
}

/// A `D3D12_GRAPHICS_PIPELINE_STATE_DESC` but its shaders and root signature.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GraphicsState {
    pub inputs: Vec<InputElement>,
    /// `D3D12_INDEX_BUFFER_STRIP_CUT_VALUE`.
    pub strip_cut: u32,
    /// `D3D12_PRIMITIVE_TOPOLOGY_TYPE`.
    pub topology_type: u32,
    pub rasterizer: Rasterizer,
    pub depth_stencil: DepthStencil,
    pub blend: Blend,
    pub sample_mask: u32,
    /// The `DXGI_FORMAT` of each render target, and of the depth target.
    pub target_formats: Vec<u32>,
    pub depth_format: u32,
    /// Count and quality.
    pub samples: [u32; 2],
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InputElement {
    pub semantic: String,
    pub index: u32,
    pub format: u32,
    pub slot: u32,
    pub offset: u32,
    pub per_instance: bool,
    pub step: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rasterizer {
    pub fill: u32,
    pub cull: u32,
    pub front_ccw: bool,
    pub depth_bias: i32,
    pub depth_bias_clamp: f32,
    pub slope_scaled_depth_bias: f32,
    pub depth_clip: bool,
    pub multisample: bool,
    pub antialiased_line: bool,
    pub forced_samples: u32,
    pub conservative: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DepthStencil {
    pub depth: bool,
    pub depth_write: bool,
    pub depth_func: u32,
    pub stencil: bool,
    pub stencil_read_mask: u32,
    pub stencil_write_mask: u32,
    pub front: StencilFace,
    pub back: StencilFace,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StencilFace {
    pub fail: u32,
    pub depth_fail: u32,
    pub pass: u32,
    pub func: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Blend {
    pub alpha_to_coverage: bool,
    pub independent: bool,
    /// Up to eight, one a render target.
    pub targets: Vec<TargetBlend>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TargetBlend {
    pub enable: bool,
    pub logic: bool,
    pub src: u32,
    pub dst: u32,
    pub op: u32,
    pub src_alpha: u32,
    pub dst_alpha: u32,
    pub op_alpha: u32,
    pub logic_op: u32,
    pub write_mask: u32,
}

/// The bytes of a buffer resource bound at an input slot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VertexBuffer {
    pub slot: u32,
    pub resource: u32,
    pub offset: u64,
    pub bytes: u32,
    pub stride: u32,
}

/// `format` `R16_UINT` or `R32_UINT`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IndexBuffer {
    pub resource: u32,
    pub offset: u64,
    pub bytes: u32,
    pub format: u32,
}

/// A render target view; `resource` none for a null view. `slices`: first and count (the
/// first depth slice and depth of a 3D view).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub resource: Option<u32>,
    pub format: u32,
    pub dimension: ViewDimension,
    pub mip: u32,
    pub slices: [u32; 2],
    pub plane: u32,
}

/// A depth stencil view; `flags` its `D3D12_DSV_FLAGS`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DepthTarget {
    pub resource: u32,
    pub format: u32,
    pub dimension: ViewDimension,
    pub mip: u32,
    pub slices: [u32; 2],
    pub flags: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Viewport {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub min_depth: f32,
    pub max_depth: f32,
}

/// `DrawInstanced` (`first` the first vertex) or `DrawIndexedInstanced` (`first` the first
/// index, `base_vertex` added to each).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Call {
    pub indexed: bool,
    pub count: u32,
    pub instances: u32,
    pub first: u32,
    pub base_vertex: i32,
    pub first_instance: u32,
}

impl Draw {
    /// Whether the draw can write its depth target: depth or stencil writes enabled where
    /// the view does not make them read-only.
    pub fn writes_depth(&self) -> bool {
        let Some(d) = &self.depth else {
            return false;
        };
        let s = &self.state.depth_stencil;
        let depth = s.depth && s.depth_write && d.flags & READ_ONLY_DEPTH == 0;
        let stencil =
            s.stencil && s.stencil_write_mask & 0xff != 0 && d.flags & READ_ONLY_STENCIL == 0;
        depth || stencil
    }

    /// The resources the draw writes through its targets.
    pub fn written(&self) -> Vec<u32> {
        let targets = self.targets.iter().filter_map(|t| t.resource);
        let depth = self
            .depth
            .iter()
            .filter(|_| self.writes_depth())
            .map(|d| d.resource);
        targets.chain(depth).collect()
    }

    /// The blobs it names.
    pub fn blobs(&self) -> Vec<&str> {
        let Some(p) = &self.partner else {
            return Vec::new();
        };
        std::iter::once(p.dxil.as_str())
            .chain(p.console.as_deref())
            .collect()
    }
}

type Result<T = ()> = std::result::Result<T, String>;

/// What a draw must hold to be replayed beside the rest of `m`.
pub fn check(m: &Manifest, d: &Draw) -> Result {
    partner(&m.program.stage, d.partner.as_ref())?;
    state(&d.state)?;
    if d.call.count == 0 || d.call.instances == 0 {
        return Err("a draw of no vertex or no instance".to_owned());
    }
    if d.viewports.len() > MOST_VIEWPORTS || d.scissors.len() > MOST_VIEWPORTS {
        return Err(format!("more than {MOST_VIEWPORTS} viewports or scissors"));
    }
    inputs(m, d)?;
    if d.targets.len() > MOST_TARGETS {
        return Err(format!(
            "{} render targets, past {MOST_TARGETS}",
            d.targets.len()
        ));
    }
    for (i, t) in d.targets.iter().enumerate() {
        let Some(resource) = t.resource else {
            continue;
        };
        attachment(m, resource, t.mip, t.slices).map_err(|e| format!("render target {i}: {e}"))?;
    }
    if let Some(depth) = &d.depth {
        attachment(m, depth.resource, depth.mip, depth.slices)
            .map_err(|e| format!("the depth target: {e}"))?;
    }
    Ok(())
}

fn partner(stage: &str, p: Option<&Partner>) -> Result {
    let other = match (stage, p) {
        ("pixel", None) => return Err("a pixel program drawn with no vertex stage".to_owned()),
        ("vertex", None) => return Ok(()),
        ("pixel", Some(p)) => ("vertex", p),
        ("vertex", Some(p)) => ("pixel", p),
        _ => {
            return Err(format!(
                "stage {stage:?}: a draw packages a vertex or pixel program"
            ));
        }
    };
    if other.1.stage != other.0 {
        return Err(format!(
            "a {stage} program drawn with a {} stage beside it",
            other.1.stage
        ));
    }
    crate::check::hex(&other.1.dxil, "the partner's DXIL blob")?;
    if let Some(console) = &other.1.console {
        crate::check::hex(console, "the partner's console blob")?;
    }
    Ok(())
}

fn state(s: &GraphicsState) -> Result {
    if s.samples[0] != 1 {
        return Err(format!(
            "{} samples a pixel: multisampled targets are not packaged",
            s.samples[0]
        ));
    }
    if s.target_formats.len() > MOST_TARGETS || s.blend.targets.len() > MOST_TARGETS {
        return Err(format!(
            "more than {MOST_TARGETS} render target formats or blends"
        ));
    }
    Ok(())
}

fn buffer_bytes(m: &Manifest, resource: u32) -> Result<u64> {
    match m.resources.get(resource as usize) {
        Some(Resource::Buffer { bytes, .. }) => Ok(*bytes),
        Some(_) => Err(format!(
            "resource {resource} is a texture where a buffer is read"
        )),
        None => Err(format!("resource {resource} is not in the package")),
    }
}

fn inside(m: &Manifest, resource: u32, offset: u64, bytes: u32) -> Result {
    let size = buffer_bytes(m, resource)?;
    if offset + u64::from(bytes) > size {
        return Err(format!("bytes {offset}+{bytes} past the buffer's {size}"));
    }
    Ok(())
}

fn inputs(m: &Manifest, d: &Draw) -> Result {
    let mut slots = std::collections::HashSet::new();
    for v in &d.vertex_buffers {
        if v.slot >= MOST_SLOTS || !slots.insert(v.slot) {
            return Err(format!(
                "vertex buffer slot {}: under {MOST_SLOTS}, once",
                v.slot
            ));
        }
        inside(m, v.resource, v.offset, v.bytes)
            .map_err(|e| format!("vertex buffer {}: {e}", v.slot))?;
    }
    match (&d.index_buffer, d.call.indexed) {
        (Some(i), true) => {
            if i.format != R16_UINT && i.format != R32_UINT {
                return Err(format!("an index buffer of format {}", i.format));
            }
            inside(m, i.resource, i.offset, i.bytes).map_err(|e| format!("the index buffer: {e}"))
        }
        (None, true) => Err("an indexed draw with no index buffer".to_owned()),
        _ => Ok(()),
    }
}

/// `slices`' count `u32::MAX`: every slice from the first (a 3D view's depth).
fn attachment(m: &Manifest, resource: u32, mip: u32, slices: [u32; 2]) -> Result {
    let count = if slices[1] == u32::MAX { 1 } else { slices[1] };
    match m.resources.get(resource as usize) {
        Some(Resource::Texture { mips, layers, .. }) => {
            if mip >= *mips || u64::from(slices[0]) + u64::from(count) > u64::from(*layers) {
                return Err(format!(
                    "mip {mip} and slices {slices:?} past the texture's {mips} and {layers}"
                ));
            }
            Ok(())
        }
        Some(_) => Err(format!(
            "resource {resource} is a buffer where a texture is drawn into"
        )),
        None => Err(format!("resource {resource} is not in the package")),
    }
}

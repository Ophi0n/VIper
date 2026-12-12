//! A draw's own in its package (`viper.draw/1`): the stage beside the program under test,
//! the fixed-function state its host pipeline was made with, the targets and the depth
//! target as the host list has them (their host textures entered in the plan, copied
//! before and after the draw), the vertex and index buffers' bytes, and what the list set
//! (topology, viewports, scissors, blend factor, stencil reference).

use std::sync::Arc;

use viper_capture::{Call, DepthTarget, Draw, GraphicsState, IndexBuffer, Partner, Target, VertexBuffer};
use windows::Win32::Graphics::Direct3D12::*;

use super::{Plan, Refused, TextureSource};
use crate::pipeline::host::{HostPipeline, Stage};
use crate::resource::HostTexture;

/// A render target or the depth target as the host list has it: its host texture (none: a
/// typed null view) and its view's description (none: the default view of the texture).
pub(crate) struct Attached<D> {
    pub(crate) texture: Option<Arc<HostTexture>>,
    pub(crate) desc: Option<D>,
}

/// What `crate::draw` knows of a draw at its call.
pub(crate) struct DrawBound {
    pub(crate) call: Call,
    /// The topology set on the host list.
    pub(crate) topology: u32,
    /// By input slot: the host copy, the byte of it the view begins at, its bytes and stride.
    pub(crate) vertex: Vec<(u32, ID3D12Resource, u64, u32, u32)>,
    /// The host copy, the byte of it the view begins at, its bytes and format.
    pub(crate) index: Option<(ID3D12Resource, u64, u32, u32)>,
    pub(crate) targets: Vec<Attached<D3D12_RENDER_TARGET_VIEW_DESC>>,
    pub(crate) depth: Option<Attached<D3D12_DEPTH_STENCIL_VIEW_DESC>>,
    pub(crate) viewports: Vec<D3D12_VIEWPORT>,
    pub(crate) scissors: Vec<[i32; 4]>,
    /// None: the list never set one.
    pub(crate) blend: Option<[f32; 4]>,
    pub(crate) stencil: u32,
    /// What the list has that a package cannot hold faithfully, said.
    pub(crate) refused: Option<&'static str>,
}

/// `D3D12_BLEND_BLEND_FACTOR`, `_INV_BLEND_FACTOR`, `_ALPHA_FACTOR`, `_INV_ALPHA_FACTOR`.
const FACTORS: [u32; 4] = [14, 15, 20, 21];

/// Whether a target's blend reads the blend factor.
fn reads_factor(s: &GraphicsState) -> bool {
    let reads = |b: &viper_capture::TargetBlend| {
        b.enable && [b.src, b.dst, b.src_alpha, b.dst_alpha].iter().any(|f| FACTORS.contains(f))
    };
    s.blend.targets.iter().any(reads)
}

/// `texture` entered in `plan`, written by the draw: its index.
fn entered(plan: &mut Plan, texture: &Arc<HostTexture>) -> u32 {
    let index = plan.index(&texture.texture);
    let r = &mut plan.resources[index as usize];
    r.texture = Some(TextureSource::Title(texture.clone()));
    r.written = true;
    index
}

fn texture_desc(texture: &HostTexture) -> D3D12_RESOURCE_DESC {
    // SAFETY: a live texture.
    unsafe { texture.texture.GetDesc() }
}

pub(super) fn target(plan: &mut Plan, t: &Attached<D3D12_RENDER_TARGET_VIEW_DESC>) -> Result<Target, Refused> {
    let described = |resource, d: &D3D12_RENDER_TARGET_VIEW_DESC| viper_capture::d3d12::target(resource, d);
    let made = match (&t.texture, &t.desc) {
        (None, Some(d)) => described(None, d),
        (None, None) => None,
        (Some(texture), Some(d)) => described(Some(entered(plan, texture)), d),
        (Some(texture), None) => {
            let index = entered(plan, texture);
            viper_capture::d3d12::whole(&texture_desc(texture)).map(|(format, dimension, slices)| Target {
                resource: Some(index),
                format,
                dimension,
                mip: 0,
                slices,
                plane: 0,
            })
        }
    };
    made.ok_or_else(|| "a render target view the package cannot describe (multisampled, or of a buffer)".to_owned())
}

fn depth(plan: &mut Plan, d: &Attached<D3D12_DEPTH_STENCIL_VIEW_DESC>) -> Result<DepthTarget, Refused> {
    let texture = d.texture.as_ref().ok_or("a depth target of no host copy")?;
    let index = plan.index(&texture.texture);
    plan.resources[index as usize].texture = Some(TextureSource::Title(texture.clone()));
    let made = match &d.desc {
        Some(desc) => viper_capture::d3d12::depth_target(index, desc),
        None => viper_capture::d3d12::whole(&texture_desc(texture)).map(|(format, dimension, slices)| DepthTarget {
            resource: index,
            format,
            dimension,
            mip: 0,
            slices,
            flags: 0,
        }),
    };
    made.ok_or_else(|| "a depth view the package cannot describe (multisampled)".to_owned())
}

/// The draw `b` of `p` whose stage `tested` is under test, its targets and buffers entered
/// in `plan`. `Err`: why it cannot be packaged faithfully.
pub(super) fn draw(plan: &mut Plan, p: &HostPipeline, tested: &Stage, b: &DrawBound) -> Result<Draw, Refused> {
    if let Some(why) = b.refused {
        return Err(why.to_owned());
    }
    let state = p.graphics.clone().ok_or("its fixed-function state is not kept (a stage or a depth bounds test of the layer's)")?;
    if state.samples[0] > 1 {
        return Err("multisampled targets".to_owned());
    }
    if b.blend.is_none() && reads_factor(&state) {
        return Err("a blend factor the list never set".to_owned());
    }
    let partner = p.stages.iter().find(|s| !std::ptr::eq(*s, tested)).map(|s| Partner {
        hash: s.shader.hash.clone(),
        stage: s.shader.stage.to_owned(),
        dxil: String::new(),
        console: None,
    });
    let targets = b.targets.iter().map(|t| target(plan, t)).collect::<Result<Vec<_>, _>>()?;
    let depth = b.depth.as_ref().map(|d| depth(plan, d)).transpose()?;
    let vertex_buffers = (b.vertex.iter())
        .map(|(slot, buffer, offset, bytes, stride)| {
            let resource = plan.index(buffer);
            plan.read(resource, *offset, u64::from(*bytes), 4, false);
            VertexBuffer { slot: *slot, resource, offset: *offset, bytes: *bytes, stride: *stride }
        })
        .collect();
    let index_buffer = b.index.as_ref().map(|(buffer, offset, bytes, format)| {
        let resource = plan.index(buffer);
        plan.read(resource, *offset, u64::from(*bytes), 4, false);
        IndexBuffer { resource, offset: *offset, bytes: *bytes, format: *format }
    });
    let draw = Draw {
        partner,
        state,
        topology: b.topology,
        vertex_buffers,
        index_buffer,
        targets,
        depth,
        viewports: b.viewports.iter().map(viper_capture::d3d12::viewport).collect(),
        scissors: b.scissors.clone(),
        blend_factor: b.blend.unwrap_or([1.0; 4]),
        stencil_ref: b.stencil,
        call: b.call.clone(),
    };
    if let Some(d) = draw.depth.as_ref().filter(|_| draw.writes_depth()) {
        plan.resources[d.resource as usize].written = true;
    }
    Ok(draw)
}

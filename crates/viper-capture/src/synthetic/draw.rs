//! Draw packages made from a synthetic vertex and pixel pair, for tests: triangles of
//! positions over square targets of 32-bit texels, root constants for each stage at the
//! same register (their visibility tells them apart), an `R32_UINT` texture the pixel stage
//! reads through a table, and a depth target if asked for. A reference (Rust) says what
//! the targets hold after the draw. The program under test is the pixel stage.

use std::path::Path;

use super::{blob_of, buffer, no_samplers, source, translation};
use crate::draw::*;
use crate::manifest::*;
use crate::package::Writer;
use crate::verdict::output_hash;

pub const R32_UINT: u32 = 42;
pub const R32_FLOAT: u32 = 41;
pub const D32_FLOAT: u32 = 40;
const R32G32B32A32_FLOAT: u32 = 2;
const TOPOLOGY_TYPE_TRIANGLE: u32 = 3;
const TRIANGLE_LIST: u32 = 4;
const FILL_SOLID: u32 = 3;
const CULL_NONE: u32 = 1;
const BLEND_ZERO: u32 = 1;
const BLEND_ONE: u32 = 2;
const OP_ADD: u32 = 1;
const LOGIC_NOOP: u32 = 4;
const WRITE_ALL: u32 = 0xf;
const STENCIL_KEEP: u32 = 1;
const FUNC_LESS: u32 = 2;
const FUNC_ALWAYS: u32 = 8;
const VERTEX: u32 = 1;
const PIXEL: u32 = 5;

/// A square of 32-bit texels before and after the draw; `add`: the pixel stage's output is
/// added to it (a render target's blend).
pub struct Plane {
    pub format: u32,
    pub add: bool,
    pub initial: Vec<u8>,
    pub expected: Vec<u8>,
}

pub struct SyntheticDraw<'a> {
    pub program: &'a str,
    pub vertex: &'a [u8],
    pub pixel: &'a [u8],
    /// The targets' side in texels.
    pub side: u32,
    /// `float4` positions at input slot 0 (`POSITION`).
    pub positions: Vec<[f32; 4]>,
    /// `R32_UINT` indices; none: the positions drawn in order.
    pub indices: Vec<u32>,
    /// Root constants at `b0 space0` of each stage (none: no parameter).
    pub vertex_constants: Vec<u32>,
    pub pixel_constants: Vec<u32>,
    /// An `R32_UINT` texture of `side` texels a side at `t0 space0` of the pixel stage
    /// (none: no table).
    pub texture: Vec<u32>,
    pub targets: Vec<Plane>,
    /// A `D32_FLOAT` target, tested `LESS` and written.
    pub depth: Option<Plane>,
}

fn dwords(values: impl IntoIterator<Item = u32>) -> Vec<u8> {
    values.into_iter().flat_map(u32::to_le_bytes).collect()
}

fn square(w: &mut Writer, format: u32, side: u32, texels: &[u8]) -> Result<Resource, String> {
    let bytes = 4 * u64::from(side) * u64::from(side);
    if texels.len() as u64 != bytes {
        return Err(format!(
            "{} bytes for a square of {side} texels of 4 bytes",
            texels.len()
        ));
    }
    Ok(Resource::Texture {
        dimension: TextureDimension::Two,
        format,
        width: u64::from(side),
        height: side,
        layers: 1,
        mips: 1,
        planes: 1,
        uav: false,
        subresources: vec![Subresource {
            row_bytes: 4 * side,
            rows: side,
            slices: 1,
            blob: blob_of(w, texels)?,
        }],
    })
}

fn blend(add: bool) -> TargetBlend {
    let (src, dst) = if add {
        (BLEND_ONE, BLEND_ONE)
    } else {
        (BLEND_ONE, BLEND_ZERO)
    };
    TargetBlend {
        enable: add,
        logic: false,
        src,
        dst,
        op: OP_ADD,
        src_alpha: src,
        dst_alpha: dst,
        op_alpha: OP_ADD,
        logic_op: LOGIC_NOOP,
        write_mask: WRITE_ALL,
    }
}

fn keep() -> StencilFace {
    StencilFace {
        fail: STENCIL_KEEP,
        depth_fail: STENCIL_KEEP,
        pass: STENCIL_KEEP,
        func: FUNC_ALWAYS,
    }
}

fn state(s: &SyntheticDraw) -> GraphicsState {
    let depth = s.depth.is_some();
    GraphicsState {
        inputs: vec![InputElement {
            semantic: "POSITION".to_owned(),
            index: 0,
            format: R32G32B32A32_FLOAT,
            slot: 0,
            offset: 0,
            per_instance: false,
            step: 0,
        }],
        strip_cut: 0,
        topology_type: TOPOLOGY_TYPE_TRIANGLE,
        rasterizer: Rasterizer {
            fill: FILL_SOLID,
            cull: CULL_NONE,
            front_ccw: false,
            depth_bias: 0,
            depth_bias_clamp: 0.0,
            slope_scaled_depth_bias: 0.0,
            depth_clip: true,
            multisample: false,
            antialiased_line: false,
            forced_samples: 0,
            conservative: 0,
        },
        depth_stencil: DepthStencil {
            depth,
            depth_write: depth,
            depth_func: FUNC_LESS,
            stencil: false,
            stencil_read_mask: 0xff,
            stencil_write_mask: 0xff,
            front: keep(),
            back: keep(),
        },
        blend: Blend {
            alpha_to_coverage: false,
            independent: true,
            targets: s.targets.iter().map(|t| blend(t.add)).collect(),
        },
        sample_mask: u32::MAX,
        target_formats: s.targets.iter().map(|t| t.format).collect(),
        depth_format: if depth { D32_FLOAT } else { 0 },
        samples: [1, 0],
    }
}

/// The root parameters and arguments of `s`: each stage's constants, then the table.
fn root(s: &SyntheticDraw) -> (RootLayout, Vec<Argument>) {
    let (mut parameters, mut visibility, mut arguments) = (Vec::new(), Vec::new(), Vec::new());
    for (constants, stage) in [(&s.vertex_constants, VERTEX), (&s.pixel_constants, PIXEL)] {
        if constants.is_empty() {
            continue;
        }
        parameters.push(Parameter::Constants {
            register: 0,
            space: 0,
            count: constants.len() as u32,
        });
        visibility.push(stage);
        arguments.push(Argument::Constants(constants.clone()));
    }
    if !s.texture.is_empty() {
        parameters.push(Parameter::Table {
            ranges: vec![Range {
                kind: RangeKind::Srv,
                register: 0,
                space: 0,
                count: 1,
                offset: 0,
                flags: 0,
            }],
        });
        visibility.push(PIXEL);
        arguments.push(Argument::Table(0));
    }
    let root = RootLayout {
        flags: 0x1,
        parameters,
        static_samplers: Vec::new(),
        visibility,
    };
    (root, arguments)
}

fn target(resource: u32, format: u32) -> Target {
    Target {
        resource: Some(resource),
        format,
        dimension: ViewDimension::Two,
        mip: 0,
        slices: [0, 1],
        plane: 0,
    }
}

/// Writes `s` as a package at `dir`.
pub fn write(dir: &Path, s: &SyntheticDraw) -> Result<Manifest, String> {
    let mut w = Writer::create(dir)?;
    let vertex_bytes = dwords(s.positions.iter().flatten().map(|f| f.to_bits()));
    let mut resources = vec![buffer(&mut w, &vertex_bytes, false)?];
    let vertex_buffers = vec![VertexBuffer {
        slot: 0,
        resource: 0,
        offset: 0,
        bytes: vertex_bytes.len() as u32,
        stride: 16,
    }];
    let index_buffer = if s.indices.is_empty() {
        None
    } else {
        let bytes = dwords(s.indices.iter().copied());
        resources.push(buffer(&mut w, &bytes, false)?);
        Some(IndexBuffer {
            resource: 1,
            offset: 0,
            bytes: bytes.len() as u32,
            format: R32_UINT,
        })
    };
    let mut heap = ViewHeap {
        size: 0,
        views: Vec::new(),
    };
    if !s.texture.is_empty() {
        resources.push(square(
            &mut w,
            R32_UINT,
            s.side,
            &dwords(s.texture.iter().copied()),
        )?);
        heap = ViewHeap {
            size: 1,
            views: vec![HeapView {
                slot: 0,
                view: View::SrvTexture {
                    resource: resources.len() as u32 - 1,
                    format: R32_UINT,
                    dimension: ViewDimension::Two,
                    mapping: 0x1688,
                    mips: [0, 1],
                    slices: [0, 1],
                    plane: 0,
                    min_lod: 0.0,
                },
            }],
        };
    }
    let (mut targets, mut outputs) = (Vec::new(), Vec::new());
    for t in &s.targets {
        if t.initial.len() != t.expected.len() {
            return Err("a target whose texels before and after differ in length".to_owned());
        }
        resources.push(square(&mut w, t.format, s.side, &t.initial)?);
        let resource = resources.len() as u32 - 1;
        targets.push(target(resource, t.format));
        outputs.push(Output {
            resource,
            hash: output_hash([&t.expected[..]]),
        });
    }
    let depth = match &s.depth {
        Some(d) => {
            resources.push(square(&mut w, D32_FLOAT, s.side, &d.initial)?);
            let resource = resources.len() as u32 - 1;
            outputs.push(Output {
                resource,
                hash: output_hash([&d.expected[..]]),
            });
            Some(DepthTarget {
                resource,
                format: D32_FLOAT,
                dimension: ViewDimension::Two,
                mip: 0,
                slices: [0, 1],
                flags: 0,
            })
        }
        None => None,
    };
    let side = s.side as f32;
    let count = if s.indices.is_empty() {
        s.positions.len()
    } else {
        s.indices.len()
    };
    let (root, arguments) = root(s);
    let draw = Draw {
        partner: Some(Partner {
            hash: format!("{}-vertex", s.program),
            stage: "vertex".to_owned(),
            dxil: w.blob(s.vertex)?,
            console: None,
        }),
        state: state(s),
        topology: TRIANGLE_LIST,
        vertex_buffers,
        index_buffer,
        targets,
        depth,
        viewports: vec![Viewport {
            x: 0.0,
            y: 0.0,
            width: side,
            height: side,
            min_depth: 0.0,
            max_depth: 1.0,
        }],
        scissors: vec![[0, 0, s.side as i32, s.side as i32]],
        blend_factor: [0.0; 4],
        stencil_ref: 0,
        call: Call {
            indexed: !s.indices.is_empty(),
            count: count as u32,
            instances: 1,
            first: 0,
            base_vertex: 0,
            first_instance: 0,
        },
    };
    let manifest = Manifest {
        schema: DRAW_SCHEMA.to_owned(),
        program: Program {
            hash: s.program.to_owned(),
            stage: "pixel".to_owned(),
        },
        translation: translation(w.blob(s.pixel)?),
        root,
        resources,
        heap,
        samplers: no_samplers(),
        arguments,
        dispatch: None,
        draw: Some(draw),
        outputs,
        capture: source(),
    };
    w.finish(&manifest)?;
    Ok(manifest)
}

//! A draw's state as D3D12's and back: the pipeline's fixed-function state, the render
//! target and depth views, the viewports. The capture reads a pipeline's description as
//! the layer made it; the replay makes a pipeline of it again.

use std::ffi::CString;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::PCSTR;

use super::{Result, slice};
use crate::draw::*;
use crate::manifest::ViewDimension;

fn rasterizer(r: &Rasterizer) -> D3D12_RASTERIZER_DESC {
    D3D12_RASTERIZER_DESC {
        FillMode: D3D12_FILL_MODE(r.fill as i32),
        CullMode: D3D12_CULL_MODE(r.cull as i32),
        FrontCounterClockwise: r.front_ccw.into(),
        DepthBias: r.depth_bias,
        DepthBiasClamp: r.depth_bias_clamp,
        SlopeScaledDepthBias: r.slope_scaled_depth_bias,
        DepthClipEnable: r.depth_clip.into(),
        MultisampleEnable: r.multisample.into(),
        AntialiasedLineEnable: r.antialiased_line.into(),
        ForcedSampleCount: r.forced_samples,
        ConservativeRaster: D3D12_CONSERVATIVE_RASTERIZATION_MODE(r.conservative as i32),
    }
}

fn rasterizer_of(r: &D3D12_RASTERIZER_DESC) -> Rasterizer {
    Rasterizer {
        fill: r.FillMode.0 as u32,
        cull: r.CullMode.0 as u32,
        front_ccw: r.FrontCounterClockwise.as_bool(),
        depth_bias: r.DepthBias,
        depth_bias_clamp: r.DepthBiasClamp,
        slope_scaled_depth_bias: r.SlopeScaledDepthBias,
        depth_clip: r.DepthClipEnable.as_bool(),
        multisample: r.MultisampleEnable.as_bool(),
        antialiased_line: r.AntialiasedLineEnable.as_bool(),
        forced_samples: r.ForcedSampleCount,
        conservative: r.ConservativeRaster.0 as u32,
    }
}

fn face(f: &StencilFace) -> D3D12_DEPTH_STENCILOP_DESC {
    D3D12_DEPTH_STENCILOP_DESC {
        StencilFailOp: D3D12_STENCIL_OP(f.fail as i32),
        StencilDepthFailOp: D3D12_STENCIL_OP(f.depth_fail as i32),
        StencilPassOp: D3D12_STENCIL_OP(f.pass as i32),
        StencilFunc: D3D12_COMPARISON_FUNC(f.func as i32),
    }
}

fn face_of(f: &D3D12_DEPTH_STENCILOP_DESC) -> StencilFace {
    StencilFace {
        fail: f.StencilFailOp.0 as u32,
        depth_fail: f.StencilDepthFailOp.0 as u32,
        pass: f.StencilPassOp.0 as u32,
        func: f.StencilFunc.0 as u32,
    }
}

fn depth_stencil(d: &DepthStencil) -> D3D12_DEPTH_STENCIL_DESC {
    D3D12_DEPTH_STENCIL_DESC {
        DepthEnable: d.depth.into(),
        DepthWriteMask: if d.depth_write {
            D3D12_DEPTH_WRITE_MASK_ALL
        } else {
            D3D12_DEPTH_WRITE_MASK_ZERO
        },
        DepthFunc: D3D12_COMPARISON_FUNC(d.depth_func as i32),
        StencilEnable: d.stencil.into(),
        StencilReadMask: d.stencil_read_mask as u8,
        StencilWriteMask: d.stencil_write_mask as u8,
        FrontFace: face(&d.front),
        BackFace: face(&d.back),
    }
}

fn depth_stencil_of(d: &D3D12_DEPTH_STENCIL_DESC) -> DepthStencil {
    DepthStencil {
        depth: d.DepthEnable.as_bool(),
        depth_write: d.DepthWriteMask == D3D12_DEPTH_WRITE_MASK_ALL,
        depth_func: d.DepthFunc.0 as u32,
        stencil: d.StencilEnable.as_bool(),
        stencil_read_mask: u32::from(d.StencilReadMask),
        stencil_write_mask: u32::from(d.StencilWriteMask),
        front: face_of(&d.FrontFace),
        back: face_of(&d.BackFace),
    }
}

fn target_blend(b: &TargetBlend) -> D3D12_RENDER_TARGET_BLEND_DESC {
    D3D12_RENDER_TARGET_BLEND_DESC {
        BlendEnable: b.enable.into(),
        LogicOpEnable: b.logic.into(),
        SrcBlend: D3D12_BLEND(b.src as i32),
        DestBlend: D3D12_BLEND(b.dst as i32),
        BlendOp: D3D12_BLEND_OP(b.op as i32),
        SrcBlendAlpha: D3D12_BLEND(b.src_alpha as i32),
        DestBlendAlpha: D3D12_BLEND(b.dst_alpha as i32),
        BlendOpAlpha: D3D12_BLEND_OP(b.op_alpha as i32),
        LogicOp: D3D12_LOGIC_OP(b.logic_op as i32),
        RenderTargetWriteMask: b.write_mask as u8,
    }
}

fn target_blend_of(b: &D3D12_RENDER_TARGET_BLEND_DESC) -> TargetBlend {
    TargetBlend {
        enable: b.BlendEnable.as_bool(),
        logic: b.LogicOpEnable.as_bool(),
        src: b.SrcBlend.0 as u32,
        dst: b.DestBlend.0 as u32,
        op: b.BlendOp.0 as u32,
        src_alpha: b.SrcBlendAlpha.0 as u32,
        dst_alpha: b.DestBlendAlpha.0 as u32,
        op_alpha: b.BlendOpAlpha.0 as u32,
        logic_op: b.LogicOp.0 as u32,
        write_mask: u32::from(b.RenderTargetWriteMask),
    }
}

/// D3D12's default blend of a render target, for the slots the manifest does not
/// describe: written whole, unblended.
fn opaque() -> D3D12_RENDER_TARGET_BLEND_DESC {
    D3D12_RENDER_TARGET_BLEND_DESC {
        SrcBlend: D3D12_BLEND_ONE,
        DestBlend: D3D12_BLEND_ZERO,
        BlendOp: D3D12_BLEND_OP_ADD,
        SrcBlendAlpha: D3D12_BLEND_ONE,
        DestBlendAlpha: D3D12_BLEND_ZERO,
        BlendOpAlpha: D3D12_BLEND_OP_ADD,
        LogicOp: D3D12_LOGIC_OP_NOOP,
        RenderTargetWriteMask: D3D12_COLOR_WRITE_ENABLE_ALL.0 as u8,
        ..Default::default()
    }
}

fn blend(b: &Blend) -> D3D12_BLEND_DESC {
    let mut desc = D3D12_BLEND_DESC {
        AlphaToCoverageEnable: b.alpha_to_coverage.into(),
        IndependentBlendEnable: b.independent.into(),
        RenderTarget: [opaque(); 8],
    };
    for (to, from) in desc.RenderTarget.iter_mut().zip(&b.targets) {
        *to = target_blend(from);
    }
    desc
}

fn blend_of(b: &D3D12_BLEND_DESC) -> Blend {
    Blend {
        alpha_to_coverage: b.AlphaToCoverageEnable.as_bool(),
        independent: b.IndependentBlendEnable.as_bool(),
        targets: b.RenderTarget.iter().map(target_blend_of).collect(),
    }
}

/// # Safety
/// `e`'s semantic name is a live C string.
unsafe fn input_of(e: &D3D12_INPUT_ELEMENT_DESC) -> InputElement {
    InputElement {
        // SAFETY: the caller's.
        semantic: unsafe { e.SemanticName.to_string() }.unwrap_or_default(),
        index: e.SemanticIndex,
        format: e.Format.0 as u32,
        slot: e.InputSlot,
        offset: e.AlignedByteOffset,
        per_instance: e.InputSlotClass == D3D12_INPUT_CLASSIFICATION_PER_INSTANCE_DATA,
        step: e.InstanceDataStepRate,
    }
}

/// The fixed-function state of a graphics pipeline's description.
///
/// # Safety
/// `d`'s input layout points at its elements, live, their names live C strings.
pub unsafe fn state(d: &D3D12_GRAPHICS_PIPELINE_STATE_DESC) -> GraphicsState {
    // SAFETY: the caller's.
    let inputs = unsafe { slice(d.InputLayout.pInputElementDescs, d.InputLayout.NumElements) };
    let targets = d.NumRenderTargets.min(8) as usize;
    GraphicsState {
        // SAFETY: the caller's.
        inputs: inputs.iter().map(|e| unsafe { input_of(e) }).collect(),
        strip_cut: d.IBStripCutValue.0 as u32,
        topology_type: d.PrimitiveTopologyType.0 as u32,
        rasterizer: rasterizer_of(&d.RasterizerState),
        depth_stencil: depth_stencil_of(&d.DepthStencilState),
        blend: blend_of(&d.BlendState),
        sample_mask: d.SampleMask,
        target_formats: d.RTVFormats[..targets].iter().map(|f| f.0 as u32).collect(),
        depth_format: d.DSVFormat.0 as u32,
        samples: [d.SampleDesc.Count, d.SampleDesc.Quality],
    }
}

fn code(dxil: &[u8]) -> D3D12_SHADER_BYTECODE {
    D3D12_SHADER_BYTECODE {
        pShaderBytecode: dxil.as_ptr().cast(),
        BytecodeLength: dxil.len(),
    }
}

/// A graphics pipeline of `s` under `root`, of vertex stage `vs` and pixel stage `ps`.
pub fn pipeline(
    device: &ID3D12Device,
    root: &ID3D12RootSignature,
    s: &GraphicsState,
    vs: &[u8],
    ps: Option<&[u8]>,
) -> Result<ID3D12PipelineState> {
    let names = (s.inputs.iter())
        .map(|e| CString::new(e.semantic.as_str()))
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|e| format!("an input's semantic: {e}"))?;
    let inputs: Vec<D3D12_INPUT_ELEMENT_DESC> = (s.inputs.iter().zip(&names))
        .map(|(e, name)| D3D12_INPUT_ELEMENT_DESC {
            SemanticName: PCSTR(name.as_ptr().cast()),
            SemanticIndex: e.index,
            Format: DXGI_FORMAT(e.format as i32),
            InputSlot: e.slot,
            AlignedByteOffset: e.offset,
            InputSlotClass: if e.per_instance {
                D3D12_INPUT_CLASSIFICATION_PER_INSTANCE_DATA
            } else {
                D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA
            },
            InstanceDataStepRate: e.step,
        })
        .collect();
    let mut formats = [DXGI_FORMAT_UNKNOWN; 8];
    for (to, &from) in formats.iter_mut().zip(&s.target_formats) {
        *to = DXGI_FORMAT(from as i32);
    }
    let desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
        // SAFETY: a borrowed pointer the description never releases.
        pRootSignature: unsafe { std::mem::transmute_copy(root) },
        VS: code(vs),
        PS: ps.map_or_else(D3D12_SHADER_BYTECODE::default, code),
        BlendState: blend(&s.blend),
        SampleMask: s.sample_mask,
        RasterizerState: rasterizer(&s.rasterizer),
        DepthStencilState: depth_stencil(&s.depth_stencil),
        InputLayout: D3D12_INPUT_LAYOUT_DESC {
            pInputElementDescs: inputs.as_ptr(),
            NumElements: inputs.len() as u32,
        },
        IBStripCutValue: D3D12_INDEX_BUFFER_STRIP_CUT_VALUE(s.strip_cut as i32),
        PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE(s.topology_type as i32),
        NumRenderTargets: s.target_formats.len() as u32,
        RTVFormats: formats,
        DSVFormat: DXGI_FORMAT(s.depth_format as i32),
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: s.samples[0],
            Quality: s.samples[1],
        },
        ..Default::default()
    };
    // SAFETY: the description points at `inputs`, `names` and the shaders, alive for the
    // call.
    unsafe { device.CreateGraphicsPipelineState(&desc) }
        .map_err(|e| format!("the graphics pipeline: {}", e.message()))
}

/// A render target view's description.
pub fn rtv_desc(t: &Target) -> D3D12_RENDER_TARGET_VIEW_DESC {
    let [first, count] = t.slices;
    let (dimension, view) = match t.dimension {
        ViewDimension::One => (
            D3D12_RTV_DIMENSION_TEXTURE1D,
            D3D12_RENDER_TARGET_VIEW_DESC_0 {
                Texture1D: D3D12_TEX1D_RTV { MipSlice: t.mip },
            },
        ),
        ViewDimension::OneArray => (
            D3D12_RTV_DIMENSION_TEXTURE1DARRAY,
            D3D12_RENDER_TARGET_VIEW_DESC_0 {
                Texture1DArray: D3D12_TEX1D_ARRAY_RTV {
                    MipSlice: t.mip,
                    FirstArraySlice: first,
                    ArraySize: count,
                },
            },
        ),
        ViewDimension::TwoArray => (
            D3D12_RTV_DIMENSION_TEXTURE2DARRAY,
            D3D12_RENDER_TARGET_VIEW_DESC_0 {
                Texture2DArray: D3D12_TEX2D_ARRAY_RTV {
                    MipSlice: t.mip,
                    FirstArraySlice: first,
                    ArraySize: count,
                    PlaneSlice: t.plane,
                },
            },
        ),
        ViewDimension::Three => (
            D3D12_RTV_DIMENSION_TEXTURE3D,
            D3D12_RENDER_TARGET_VIEW_DESC_0 {
                Texture3D: D3D12_TEX3D_RTV {
                    MipSlice: t.mip,
                    FirstWSlice: first,
                    WSize: count,
                },
            },
        ),
        _ => (
            D3D12_RTV_DIMENSION_TEXTURE2D,
            D3D12_RENDER_TARGET_VIEW_DESC_0 {
                Texture2D: D3D12_TEX2D_RTV {
                    MipSlice: t.mip,
                    PlaneSlice: t.plane,
                },
            },
        ),
    };
    D3D12_RENDER_TARGET_VIEW_DESC {
        Format: DXGI_FORMAT(t.format as i32),
        ViewDimension: dimension,
        Anonymous: view,
    }
}

/// The render target view `d` describes, of `resource`; none for a buffer's or a
/// multisampled view.
pub fn target(resource: Option<u32>, d: &D3D12_RENDER_TARGET_VIEW_DESC) -> Option<Target> {
    // SAFETY: the union's member the dimension names.
    let (dimension, mip, slices, plane) = unsafe {
        let v = &d.Anonymous;
        match d.ViewDimension {
            D3D12_RTV_DIMENSION_TEXTURE1D => (ViewDimension::One, v.Texture1D.MipSlice, [0, 1], 0),
            D3D12_RTV_DIMENSION_TEXTURE1DARRAY => {
                let a = v.Texture1DArray;
                (
                    ViewDimension::OneArray,
                    a.MipSlice,
                    [a.FirstArraySlice, a.ArraySize],
                    0,
                )
            }
            D3D12_RTV_DIMENSION_TEXTURE2D => {
                let a = v.Texture2D;
                (ViewDimension::Two, a.MipSlice, [0, 1], a.PlaneSlice)
            }
            D3D12_RTV_DIMENSION_TEXTURE2DARRAY => {
                let a = v.Texture2DArray;
                (
                    ViewDimension::TwoArray,
                    a.MipSlice,
                    [a.FirstArraySlice, a.ArraySize],
                    a.PlaneSlice,
                )
            }
            D3D12_RTV_DIMENSION_TEXTURE3D => {
                let a = v.Texture3D;
                (
                    ViewDimension::Three,
                    a.MipSlice,
                    [a.FirstWSlice, a.WSize],
                    0,
                )
            }
            _ => return None,
        }
    };
    Some(Target {
        resource,
        format: d.Format.0 as u32,
        dimension,
        mip,
        slices,
        plane,
    })
}

/// A depth stencil view's description.
pub fn dsv_desc(t: &DepthTarget) -> D3D12_DEPTH_STENCIL_VIEW_DESC {
    let [first, count] = t.slices;
    let (dimension, view) = match t.dimension {
        ViewDimension::One => (
            D3D12_DSV_DIMENSION_TEXTURE1D,
            D3D12_DEPTH_STENCIL_VIEW_DESC_0 {
                Texture1D: D3D12_TEX1D_DSV { MipSlice: t.mip },
            },
        ),
        ViewDimension::OneArray => (
            D3D12_DSV_DIMENSION_TEXTURE1DARRAY,
            D3D12_DEPTH_STENCIL_VIEW_DESC_0 {
                Texture1DArray: D3D12_TEX1D_ARRAY_DSV {
                    MipSlice: t.mip,
                    FirstArraySlice: first,
                    ArraySize: count,
                },
            },
        ),
        ViewDimension::TwoArray => (
            D3D12_DSV_DIMENSION_TEXTURE2DARRAY,
            D3D12_DEPTH_STENCIL_VIEW_DESC_0 {
                Texture2DArray: D3D12_TEX2D_ARRAY_DSV {
                    MipSlice: t.mip,
                    FirstArraySlice: first,
                    ArraySize: count,
                },
            },
        ),
        _ => (
            D3D12_DSV_DIMENSION_TEXTURE2D,
            D3D12_DEPTH_STENCIL_VIEW_DESC_0 {
                Texture2D: D3D12_TEX2D_DSV { MipSlice: t.mip },
            },
        ),
    };
    D3D12_DEPTH_STENCIL_VIEW_DESC {
        Format: DXGI_FORMAT(t.format as i32),
        ViewDimension: dimension,
        Flags: D3D12_DSV_FLAGS(t.flags as i32),
        Anonymous: view,
    }
}

/// The depth stencil view `d` describes, of `resource`; none for a multisampled view.
pub fn depth_target(resource: u32, d: &D3D12_DEPTH_STENCIL_VIEW_DESC) -> Option<DepthTarget> {
    // SAFETY: the union's member the dimension names.
    let (dimension, mip, slices) = unsafe {
        let v = &d.Anonymous;
        match d.ViewDimension {
            D3D12_DSV_DIMENSION_TEXTURE1D => (ViewDimension::One, v.Texture1D.MipSlice, [0, 1]),
            D3D12_DSV_DIMENSION_TEXTURE1DARRAY => {
                let a = v.Texture1DArray;
                (
                    ViewDimension::OneArray,
                    a.MipSlice,
                    [a.FirstArraySlice, a.ArraySize],
                )
            }
            D3D12_DSV_DIMENSION_TEXTURE2D => (ViewDimension::Two, v.Texture2D.MipSlice, [0, 1]),
            D3D12_DSV_DIMENSION_TEXTURE2DARRAY => {
                let a = v.Texture2DArray;
                (
                    ViewDimension::TwoArray,
                    a.MipSlice,
                    [a.FirstArraySlice, a.ArraySize],
                )
            }
            _ => return None,
        }
    };
    Some(DepthTarget {
        resource,
        format: d.Format.0 as u32,
        dimension,
        mip,
        slices,
        flags: d.Flags.0 as u32,
    })
}

/// The view a target written with no description takes of its texture: mip 0, every
/// slice, the texture's format.
pub fn whole(d: &D3D12_RESOURCE_DESC) -> Option<(u32, ViewDimension, [u32; 2])> {
    let layers = u32::from(d.DepthOrArraySize);
    let dimension = match (d.Dimension, layers > 1) {
        (D3D12_RESOURCE_DIMENSION_TEXTURE1D, false) => ViewDimension::One,
        (D3D12_RESOURCE_DIMENSION_TEXTURE1D, true) => ViewDimension::OneArray,
        (D3D12_RESOURCE_DIMENSION_TEXTURE2D, false) => ViewDimension::Two,
        (D3D12_RESOURCE_DIMENSION_TEXTURE2D, true) => ViewDimension::TwoArray,
        (D3D12_RESOURCE_DIMENSION_TEXTURE3D, _) => ViewDimension::Three,
        _ => return None,
    };
    (d.SampleDesc.Count <= 1).then_some((d.Format.0 as u32, dimension, [0, layers]))
}

pub fn viewport(v: &D3D12_VIEWPORT) -> Viewport {
    Viewport {
        x: v.TopLeftX,
        y: v.TopLeftY,
        width: v.Width,
        height: v.Height,
        min_depth: v.MinDepth,
        max_depth: v.MaxDepth,
    }
}

pub fn viewport_desc(v: &Viewport) -> D3D12_VIEWPORT {
    D3D12_VIEWPORT {
        TopLeftX: v.x,
        TopLeftY: v.y,
        Width: v.width,
        Height: v.height,
        MinDepth: v.min_depth,
        MaxDepth: v.max_depth,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fixed_function_state_survives_its_d3d12_descriptions() {
        let r = Rasterizer {
            fill: 3,
            cull: 2,
            front_ccw: true,
            depth_bias: -4,
            depth_bias_clamp: 0.5,
            slope_scaled_depth_bias: 1.5,
            depth_clip: false,
            multisample: false,
            antialiased_line: true,
            forced_samples: 0,
            conservative: 1,
        };
        assert_eq!(rasterizer_of(&rasterizer(&r)), r);
        let d = DepthStencil {
            depth: true,
            depth_write: false,
            depth_func: 4,
            stencil: true,
            stencil_read_mask: 0x0f,
            stencil_write_mask: 0xf0,
            front: StencilFace {
                fail: 1,
                depth_fail: 2,
                pass: 3,
                func: 8,
            },
            back: StencilFace {
                fail: 4,
                depth_fail: 5,
                pass: 6,
                func: 1,
            },
        };
        assert_eq!(depth_stencil_of(&depth_stencil(&d)), d);
        let b = Blend {
            alpha_to_coverage: true,
            independent: true,
            targets: (0..8)
                .map(|n| TargetBlend {
                    enable: n % 2 == 0,
                    logic: false,
                    src: 5,
                    dst: 6,
                    op: 1,
                    src_alpha: 2,
                    dst_alpha: 1,
                    op_alpha: 3,
                    logic_op: 4,
                    write_mask: n,
                })
                .collect(),
        };
        assert_eq!(blend_of(&blend(&b)), b);
        let short = Blend {
            targets: b.targets[..1].to_vec(),
            ..b.clone()
        };
        assert_eq!(
            blend_of(&blend(&short)).targets[1],
            target_blend_of(&opaque())
        );
    }

    #[test]
    fn target_views_survive_their_d3d12_descriptions() {
        let targets = [
            (ViewDimension::Two, [0, 1], 1),
            (ViewDimension::TwoArray, [2, 3], 0),
            (ViewDimension::Three, [1, u32::MAX], 0),
            (ViewDimension::One, [0, 1], 0),
            (ViewDimension::OneArray, [4, 2], 0),
        ];
        for (dimension, slices, plane) in targets {
            let t = Target {
                resource: Some(3),
                format: 28,
                dimension,
                mip: 1,
                slices,
                plane,
            };
            assert_eq!(target(Some(3), &rtv_desc(&t)), Some(t.clone()), "{t:?}");
        }
        for (dimension, slices) in [
            (ViewDimension::Two, [0, 1]),
            (ViewDimension::TwoArray, [1, 2]),
            (ViewDimension::OneArray, [0, 4]),
        ] {
            let d = DepthTarget {
                resource: 2,
                format: 40,
                dimension,
                mip: 0,
                slices,
                flags: READ_ONLY_STENCIL,
            };
            assert_eq!(depth_target(2, &dsv_desc(&d)), Some(d.clone()), "{d:?}");
        }
        let v = Viewport {
            x: 1.0,
            y: 2.0,
            width: 640.0,
            height: 360.0,
            min_depth: 0.0,
            max_depth: 1.0,
        };
        assert_eq!(viewport(&viewport_desc(&v)), v);
    }
}

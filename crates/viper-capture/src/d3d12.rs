//! The manifest's descriptions as D3D12's and back, for the two sides that touch D3D12:
//! the layer's capture (D3D12 to manifest) and `viper-probe replay` (manifest to D3D12).
//! One place, so that what is captured is what is replayed.

use windows::Win32::Graphics::Direct3D::ID3DBlob;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use crate::manifest::*;

mod graphics;

pub use graphics::*;

type Result<T> = std::result::Result<T, String>;

fn range_type(kind: RangeKind) -> D3D12_DESCRIPTOR_RANGE_TYPE {
    match kind {
        RangeKind::Srv => D3D12_DESCRIPTOR_RANGE_TYPE_SRV,
        RangeKind::Uav => D3D12_DESCRIPTOR_RANGE_TYPE_UAV,
        RangeKind::Cbv => D3D12_DESCRIPTOR_RANGE_TYPE_CBV,
        RangeKind::Sampler => D3D12_DESCRIPTOR_RANGE_TYPE_SAMPLER,
    }
}

fn range_kind(kind: D3D12_DESCRIPTOR_RANGE_TYPE) -> Result<RangeKind> {
    match kind {
        D3D12_DESCRIPTOR_RANGE_TYPE_SRV => Ok(RangeKind::Srv),
        D3D12_DESCRIPTOR_RANGE_TYPE_UAV => Ok(RangeKind::Uav),
        D3D12_DESCRIPTOR_RANGE_TYPE_CBV => Ok(RangeKind::Cbv),
        D3D12_DESCRIPTOR_RANGE_TYPE_SAMPLER => Ok(RangeKind::Sampler),
        other => Err(format!("descriptor range type {}", other.0)),
    }
}

fn descriptor(register: u32, space: u32, flags: u32) -> D3D12_ROOT_PARAMETER1_0 {
    D3D12_ROOT_PARAMETER1_0 {
        Descriptor: D3D12_ROOT_DESCRIPTOR1 {
            ShaderRegister: register,
            RegisterSpace: space,
            Flags: D3D12_ROOT_DESCRIPTOR_FLAGS(flags as i32),
        },
    }
}

fn static_sampler(s: &StaticSampler, visibility: u32) -> D3D12_STATIC_SAMPLER_DESC {
    D3D12_STATIC_SAMPLER_DESC {
        Filter: D3D12_FILTER(s.filter as i32),
        AddressU: D3D12_TEXTURE_ADDRESS_MODE(s.address[0] as i32),
        AddressV: D3D12_TEXTURE_ADDRESS_MODE(s.address[1] as i32),
        AddressW: D3D12_TEXTURE_ADDRESS_MODE(s.address[2] as i32),
        MipLODBias: s.mip_lod_bias,
        MaxAnisotropy: s.max_anisotropy,
        ComparisonFunc: D3D12_COMPARISON_FUNC(s.comparison as i32),
        BorderColor: D3D12_STATIC_BORDER_COLOR(s.border as i32),
        MinLOD: s.min_lod,
        MaxLOD: s.max_lod,
        ShaderRegister: s.register,
        RegisterSpace: s.space,
        ShaderVisibility: D3D12_SHADER_VISIBILITY(visibility as i32),
    }
}

/// `layout` serialized as a version 1.1 root signature, each parameter and static sampler
/// visible to the stages its visibility says (all of them when it says none).
pub fn serialize_root(layout: &RootLayout) -> Result<Vec<u8>> {
    let ranges: Vec<Vec<D3D12_DESCRIPTOR_RANGE1>> = layout
        .parameters
        .iter()
        .map(|p| match p {
            Parameter::Table { ranges } => ranges
                .iter()
                .map(|g| D3D12_DESCRIPTOR_RANGE1 {
                    RangeType: range_type(g.kind),
                    NumDescriptors: g.count,
                    BaseShaderRegister: g.register,
                    RegisterSpace: g.space,
                    Flags: D3D12_DESCRIPTOR_RANGE_FLAGS(g.flags as i32),
                    OffsetInDescriptorsFromTableStart: g.offset,
                })
                .collect(),
            _ => Vec::new(),
        })
        .collect();
    let params: Vec<D3D12_ROOT_PARAMETER1> = layout
        .parameters
        .iter()
        .zip(&ranges)
        .enumerate()
        .map(|(i, (p, table))| {
            let (kind, body) = match *p {
                Parameter::Constants {
                    register,
                    space,
                    count,
                } => (
                    D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
                    D3D12_ROOT_PARAMETER1_0 {
                        Constants: D3D12_ROOT_CONSTANTS {
                            ShaderRegister: register,
                            RegisterSpace: space,
                            Num32BitValues: count,
                        },
                    },
                ),
                Parameter::Cbv {
                    register,
                    space,
                    flags,
                } => (
                    D3D12_ROOT_PARAMETER_TYPE_CBV,
                    descriptor(register, space, flags),
                ),
                Parameter::Srv {
                    register,
                    space,
                    flags,
                } => (
                    D3D12_ROOT_PARAMETER_TYPE_SRV,
                    descriptor(register, space, flags),
                ),
                Parameter::Uav {
                    register,
                    space,
                    flags,
                } => (
                    D3D12_ROOT_PARAMETER_TYPE_UAV,
                    descriptor(register, space, flags),
                ),
                Parameter::Table { .. } => (
                    D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
                    D3D12_ROOT_PARAMETER1_0 {
                        DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE1 {
                            NumDescriptorRanges: table.len() as u32,
                            pDescriptorRanges: table.as_ptr(),
                        },
                    },
                ),
            };
            D3D12_ROOT_PARAMETER1 {
                ParameterType: kind,
                Anonymous: body,
                ShaderVisibility: D3D12_SHADER_VISIBILITY(layout.visibility_of(i) as i32),
            }
        })
        .collect();
    let first = layout.parameters.len();
    let samplers: Vec<D3D12_STATIC_SAMPLER_DESC> = (layout.static_samplers.iter().enumerate())
        .map(|(n, s)| static_sampler(s, layout.visibility_of(first + n)))
        .collect();
    let desc = D3D12_VERSIONED_ROOT_SIGNATURE_DESC {
        Version: D3D_ROOT_SIGNATURE_VERSION_1_1,
        Anonymous: D3D12_VERSIONED_ROOT_SIGNATURE_DESC_0 {
            Desc_1_1: D3D12_ROOT_SIGNATURE_DESC1 {
                NumParameters: params.len() as u32,
                pParameters: params.as_ptr(),
                NumStaticSamplers: samplers.len() as u32,
                pStaticSamplers: samplers.as_ptr(),
                Flags: D3D12_ROOT_SIGNATURE_FLAGS(layout.flags as i32),
            },
        },
    };
    let (mut blob, mut error): (Option<ID3DBlob>, Option<ID3DBlob>) = (None, None);
    // SAFETY: the description points at `params`, `ranges` and `samplers`, alive for the
    // call; the out pointers are valid.
    let made = unsafe { D3D12SerializeVersionedRootSignature(&desc, &mut blob, Some(&mut error)) };
    if let Err(e) = made {
        let said = error.map(|b| {
            String::from_utf8_lossy(&blob_bytes(&b))
                .trim_end_matches('\0')
                .to_owned()
        });
        return Err(format!(
            "the root signature: {} {}",
            e.message(),
            said.unwrap_or_default()
        ));
    }
    blob.map(|b| blob_bytes(&b))
        .ok_or_else(|| "the root signature: no blob".to_owned())
}

fn blob_bytes(blob: &ID3DBlob) -> Vec<u8> {
    // SAFETY: the blob owns `GetBufferSize` bytes at `GetBufferPointer` while it lives.
    unsafe {
        std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize())
    }
    .to_vec()
}

/// The layout of a serialized root signature, read back as version 1.1.
pub fn root_layout(serialized: &[u8]) -> Result<RootLayout> {
    let mut made = std::ptr::null_mut();
    // SAFETY: the bytes live for the call; the out pointer is valid.
    unsafe {
        D3D12CreateVersionedRootSignatureDeserializer(
            serialized.as_ptr().cast(),
            serialized.len(),
            &ID3D12VersionedRootSignatureDeserializer::IID,
            &mut made,
        )
    }
    .map_err(|e| format!("the root signature: {}", e.message()))?;
    // SAFETY: the call succeeded and gave an owned interface of that IID.
    let reader = unsafe { ID3D12VersionedRootSignatureDeserializer::from_raw(made) };
    // SAFETY: the description returned lives as long as the deserializer.
    let desc = unsafe { reader.GetRootSignatureDescAtVersion(D3D_ROOT_SIGNATURE_VERSION_1_1) }
        .map_err(|e| format!("the root signature: {}", e.message()))?;
    // SAFETY: version 1.1 was asked for; its arrays hold the counts given.
    unsafe {
        let d = &(*desc).Anonymous.Desc_1_1;
        let params = slice(d.pParameters, d.NumParameters);
        let samplers = slice(d.pStaticSamplers, d.NumStaticSamplers);
        Ok(RootLayout {
            flags: d.Flags.0 as u32,
            parameters: params.iter().map(|p| parameter(p)).collect::<Result<_>>()?,
            static_samplers: samplers.iter().map(sampler_of_static).collect(),
            visibility: visibility(
                params.iter().map(|p| p.ShaderVisibility),
                samplers.iter().map(|s| s.ShaderVisibility),
            ),
        })
    }
}

/// The visibilities of the parameters then the static samplers, none where all are
/// visible to every stage.
fn visibility(
    params: impl Iterator<Item = D3D12_SHADER_VISIBILITY>,
    samplers: impl Iterator<Item = D3D12_SHADER_VISIBILITY>,
) -> Vec<u32> {
    let all: Vec<u32> = params.chain(samplers).map(|v| v.0 as u32).collect();
    if all.iter().all(|&v| v == 0) {
        return Vec::new();
    }
    all
}

/// # Safety
/// `at` points at `n` values, or `n` is 0.
unsafe fn slice<'a, T>(at: *const T, n: u32) -> &'a [T] {
    if n == 0 {
        return &[];
    }
    // SAFETY: the caller's.
    unsafe { std::slice::from_raw_parts(at, n as usize) }
}

/// # Safety
/// A parameter of a root signature description that lives while it is read.
unsafe fn parameter(p: &D3D12_ROOT_PARAMETER1) -> Result<Parameter> {
    // SAFETY: the union's member the parameter type names.
    unsafe {
        let view = |p: &D3D12_ROOT_PARAMETER1| {
            let d = p.Anonymous.Descriptor;
            (d.ShaderRegister, d.RegisterSpace, d.Flags.0 as u32)
        };
        Ok(match p.ParameterType {
            D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS => {
                let c = p.Anonymous.Constants;
                Parameter::Constants {
                    register: c.ShaderRegister,
                    space: c.RegisterSpace,
                    count: c.Num32BitValues,
                }
            }
            D3D12_ROOT_PARAMETER_TYPE_CBV => {
                let (register, space, flags) = view(p);
                Parameter::Cbv {
                    register,
                    space,
                    flags,
                }
            }
            D3D12_ROOT_PARAMETER_TYPE_SRV => {
                let (register, space, flags) = view(p);
                Parameter::Srv {
                    register,
                    space,
                    flags,
                }
            }
            D3D12_ROOT_PARAMETER_TYPE_UAV => {
                let (register, space, flags) = view(p);
                Parameter::Uav {
                    register,
                    space,
                    flags,
                }
            }
            D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE => {
                let t = p.Anonymous.DescriptorTable;
                let ranges = slice(t.pDescriptorRanges, t.NumDescriptorRanges)
                    .iter()
                    .map(|g| {
                        Ok(Range {
                            kind: range_kind(g.RangeType)?,
                            register: g.BaseShaderRegister,
                            space: g.RegisterSpace,
                            count: g.NumDescriptors,
                            offset: g.OffsetInDescriptorsFromTableStart,
                            flags: g.Flags.0 as u32,
                        })
                    })
                    .collect::<Result<_>>()?;
                Parameter::Table { ranges }
            }
            other => return Err(format!("root parameter type {}", other.0)),
        })
    }
}

fn sampler_of_static(s: &D3D12_STATIC_SAMPLER_DESC) -> StaticSampler {
    StaticSampler {
        register: s.ShaderRegister,
        space: s.RegisterSpace,
        filter: s.Filter.0 as u32,
        address: [
            s.AddressU.0 as u32,
            s.AddressV.0 as u32,
            s.AddressW.0 as u32,
        ],
        mip_lod_bias: s.MipLODBias,
        max_anisotropy: s.MaxAnisotropy,
        comparison: s.ComparisonFunc.0 as u32,
        border: s.BorderColor.0 as u32,
        min_lod: s.MinLOD,
        max_lod: s.MaxLOD,
    }
}

pub fn sampler_desc(s: &Sampler) -> D3D12_SAMPLER_DESC {
    D3D12_SAMPLER_DESC {
        Filter: D3D12_FILTER(s.filter as i32),
        AddressU: D3D12_TEXTURE_ADDRESS_MODE(s.address[0] as i32),
        AddressV: D3D12_TEXTURE_ADDRESS_MODE(s.address[1] as i32),
        AddressW: D3D12_TEXTURE_ADDRESS_MODE(s.address[2] as i32),
        MipLODBias: s.mip_lod_bias,
        MaxAnisotropy: s.max_anisotropy,
        ComparisonFunc: D3D12_COMPARISON_FUNC(s.comparison as i32),
        BorderColor: s.border,
        MinLOD: s.min_lod,
        MaxLOD: s.max_lod,
    }
}

pub fn sampler(d: &D3D12_SAMPLER_DESC) -> Sampler {
    Sampler {
        filter: d.Filter.0 as u32,
        address: [
            d.AddressU.0 as u32,
            d.AddressV.0 as u32,
            d.AddressW.0 as u32,
        ],
        mip_lod_bias: d.MipLODBias,
        max_anisotropy: d.MaxAnisotropy,
        comparison: d.ComparisonFunc.0 as u32,
        border: d.BorderColor,
        min_lod: d.MinLOD,
        max_lod: d.MaxLOD,
    }
}

const SRV_DIMENSIONS: [(D3D12_SRV_DIMENSION, ViewDimension); 8] = [
    (D3D12_SRV_DIMENSION_BUFFER, ViewDimension::Buffer),
    (D3D12_SRV_DIMENSION_TEXTURE1D, ViewDimension::One),
    (D3D12_SRV_DIMENSION_TEXTURE1DARRAY, ViewDimension::OneArray),
    (D3D12_SRV_DIMENSION_TEXTURE2D, ViewDimension::Two),
    (D3D12_SRV_DIMENSION_TEXTURE2DARRAY, ViewDimension::TwoArray),
    (D3D12_SRV_DIMENSION_TEXTURE3D, ViewDimension::Three),
    (D3D12_SRV_DIMENSION_TEXTURECUBE, ViewDimension::Cube),
    (
        D3D12_SRV_DIMENSION_TEXTURECUBEARRAY,
        ViewDimension::CubeArray,
    ),
];

const UAV_DIMENSIONS: [(D3D12_UAV_DIMENSION, ViewDimension); 6] = [
    (D3D12_UAV_DIMENSION_BUFFER, ViewDimension::Buffer),
    (D3D12_UAV_DIMENSION_TEXTURE1D, ViewDimension::One),
    (D3D12_UAV_DIMENSION_TEXTURE1DARRAY, ViewDimension::OneArray),
    (D3D12_UAV_DIMENSION_TEXTURE2D, ViewDimension::Two),
    (D3D12_UAV_DIMENSION_TEXTURE2DARRAY, ViewDimension::TwoArray),
    (D3D12_UAV_DIMENSION_TEXTURE3D, ViewDimension::Three),
];

fn srv_dimension(d: ViewDimension) -> D3D12_SRV_DIMENSION {
    SRV_DIMENSIONS
        .iter()
        .find(|x| x.1 == d)
        .map_or(D3D12_SRV_DIMENSION_UNKNOWN, |x| x.0)
}

fn uav_dimension(d: ViewDimension) -> D3D12_UAV_DIMENSION {
    UAV_DIMENSIONS
        .iter()
        .find(|x| x.1 == d)
        .map_or(D3D12_UAV_DIMENSION_UNKNOWN, |x| x.0)
}

fn buffer_format(format: u32, raw: bool) -> DXGI_FORMAT {
    if raw {
        DXGI_FORMAT_R32_TYPELESS
    } else {
        DXGI_FORMAT(format as i32)
    }
}

fn srv_buffer(
    format: u32,
    first: u64,
    elements: u32,
    stride: u32,
    raw: bool,
) -> D3D12_SHADER_RESOURCE_VIEW_DESC {
    D3D12_SHADER_RESOURCE_VIEW_DESC {
        Format: buffer_format(format, raw),
        ViewDimension: D3D12_SRV_DIMENSION_BUFFER,
        Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
        Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
            Buffer: D3D12_BUFFER_SRV {
                FirstElement: first,
                NumElements: elements,
                StructureByteStride: stride,
                Flags: if raw {
                    D3D12_BUFFER_SRV_FLAG_RAW
                } else {
                    D3D12_BUFFER_SRV_FLAG_NONE
                },
            },
        },
    }
}

fn uav_buffer(
    format: u32,
    first: u64,
    elements: u32,
    stride: u32,
    raw: bool,
) -> D3D12_UNORDERED_ACCESS_VIEW_DESC {
    D3D12_UNORDERED_ACCESS_VIEW_DESC {
        Format: buffer_format(format, raw),
        ViewDimension: D3D12_UAV_DIMENSION_BUFFER,
        Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
            Buffer: D3D12_BUFFER_UAV {
                FirstElement: first,
                NumElements: elements,
                StructureByteStride: stride,
                CounterOffsetInBytes: 0,
                Flags: if raw {
                    D3D12_BUFFER_UAV_FLAG_RAW
                } else {
                    D3D12_BUFFER_UAV_FLAG_NONE
                },
            },
        },
    }
}

/// A shader resource view's description (a null view's included).
pub fn srv_desc(view: &View) -> Option<D3D12_SHADER_RESOURCE_VIEW_DESC> {
    match *view {
        View::SrvBuffer {
            format,
            first,
            elements,
            stride,
            raw,
            ..
        } => Some(srv_buffer(format, first, elements, stride, raw)),
        View::NullSrv {
            dimension: ViewDimension::Buffer,
            format,
            raw,
        } => Some(srv_buffer(format, 0, 1, 0, raw)),
        View::NullSrv {
            dimension, format, ..
        } => Some(srv_texture(dimension, format, 0, [0, 1], [0, 1], 0, 0.0)),
        View::SrvTexture {
            format,
            dimension,
            mapping,
            mips,
            slices,
            plane,
            min_lod,
            ..
        } => Some(srv_texture(
            dimension, format, mapping, mips, slices, plane, min_lod,
        )),
        _ => None,
    }
}

fn srv_texture(
    dimension: ViewDimension,
    format: u32,
    mapping: u32,
    [most, levels]: [u32; 2],
    [first, size]: [u32; 2],
    plane: u32,
    clamp: f32,
) -> D3D12_SHADER_RESOURCE_VIEW_DESC {
    let mapping = if mapping == 0 {
        D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING
    } else {
        mapping
    };
    let body = match dimension {
        ViewDimension::One => D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
            Texture1D: D3D12_TEX1D_SRV {
                MostDetailedMip: most,
                MipLevels: levels,
                ResourceMinLODClamp: clamp,
            },
        },
        ViewDimension::OneArray => D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
            Texture1DArray: D3D12_TEX1D_ARRAY_SRV {
                MostDetailedMip: most,
                MipLevels: levels,
                FirstArraySlice: first,
                ArraySize: size,
                ResourceMinLODClamp: clamp,
            },
        },
        ViewDimension::Two | ViewDimension::Buffer => D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
            Texture2D: D3D12_TEX2D_SRV {
                MostDetailedMip: most,
                MipLevels: levels,
                PlaneSlice: plane,
                ResourceMinLODClamp: clamp,
            },
        },
        ViewDimension::TwoArray => D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
            Texture2DArray: D3D12_TEX2D_ARRAY_SRV {
                MostDetailedMip: most,
                MipLevels: levels,
                FirstArraySlice: first,
                ArraySize: size,
                PlaneSlice: plane,
                ResourceMinLODClamp: clamp,
            },
        },
        ViewDimension::Three => D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
            Texture3D: D3D12_TEX3D_SRV {
                MostDetailedMip: most,
                MipLevels: levels,
                ResourceMinLODClamp: clamp,
            },
        },
        ViewDimension::Cube => D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
            TextureCube: D3D12_TEXCUBE_SRV {
                MostDetailedMip: most,
                MipLevels: levels,
                ResourceMinLODClamp: clamp,
            },
        },
        ViewDimension::CubeArray => D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
            TextureCubeArray: D3D12_TEXCUBE_ARRAY_SRV {
                MostDetailedMip: most,
                MipLevels: levels,
                First2DArrayFace: first,
                NumCubes: size,
                ResourceMinLODClamp: clamp,
            },
        },
    };
    D3D12_SHADER_RESOURCE_VIEW_DESC {
        Format: DXGI_FORMAT(format as i32),
        ViewDimension: srv_dimension(dimension),
        Shader4ComponentMapping: mapping,
        Anonymous: body,
    }
}

/// An unordered access view's description (a null view's included).
pub fn uav_desc(view: &View) -> Option<D3D12_UNORDERED_ACCESS_VIEW_DESC> {
    match *view {
        View::UavBuffer {
            format,
            first,
            elements,
            stride,
            raw,
            ..
        } => Some(uav_buffer(format, first, elements, stride, raw)),
        View::NullUav {
            dimension: ViewDimension::Buffer,
            format,
            raw,
        } => Some(uav_buffer(format, 0, 1, 0, raw)),
        View::NullUav {
            dimension, format, ..
        } => Some(uav_texture(dimension, format, 0, [0, 1], 0)),
        View::UavTexture {
            format,
            dimension,
            mip,
            slices,
            plane,
            ..
        } => Some(uav_texture(dimension, format, mip, slices, plane)),
        _ => None,
    }
}

fn uav_texture(
    dimension: ViewDimension,
    format: u32,
    mip: u32,
    [first, size]: [u32; 2],
    plane: u32,
) -> D3D12_UNORDERED_ACCESS_VIEW_DESC {
    let body = match dimension {
        ViewDimension::One => D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
            Texture1D: D3D12_TEX1D_UAV { MipSlice: mip },
        },
        ViewDimension::OneArray => D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
            Texture1DArray: D3D12_TEX1D_ARRAY_UAV {
                MipSlice: mip,
                FirstArraySlice: first,
                ArraySize: size,
            },
        },
        ViewDimension::TwoArray | ViewDimension::Cube | ViewDimension::CubeArray => {
            D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                Texture2DArray: D3D12_TEX2D_ARRAY_UAV {
                    MipSlice: mip,
                    FirstArraySlice: first,
                    ArraySize: size,
                    PlaneSlice: plane,
                },
            }
        }
        ViewDimension::Three => D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
            Texture3D: D3D12_TEX3D_UAV {
                MipSlice: mip,
                FirstWSlice: first,
                WSize: size,
            },
        },
        ViewDimension::Two | ViewDimension::Buffer => D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
            Texture2D: D3D12_TEX2D_UAV {
                MipSlice: mip,
                PlaneSlice: plane,
            },
        },
    };
    let dimension = match dimension {
        ViewDimension::Cube | ViewDimension::CubeArray => ViewDimension::TwoArray,
        other => other,
    };
    D3D12_UNORDERED_ACCESS_VIEW_DESC {
        Format: DXGI_FORMAT(format as i32),
        ViewDimension: uav_dimension(dimension),
        Anonymous: body,
    }
}

/// The view a shader resource view description makes of `resource` (none: a null view).
pub fn srv_view(resource: Option<u32>, d: &D3D12_SHADER_RESOURCE_VIEW_DESC) -> Option<View> {
    let dimension = SRV_DIMENSIONS.iter().find(|x| x.0 == d.ViewDimension)?.1;
    let raw_buffer = dimension == ViewDimension::Buffer
        // SAFETY: a buffer view's member.
        && unsafe { d.Anonymous.Buffer }.Flags.contains(D3D12_BUFFER_SRV_FLAG_RAW);
    let format = if raw_buffer { 0 } else { d.Format.0 as u32 };
    // SAFETY: each arm reads the union's member its dimension names.
    unsafe {
        if dimension == ViewDimension::Buffer {
            let b = d.Anonymous.Buffer;
            let raw = b.Flags.contains(D3D12_BUFFER_SRV_FLAG_RAW);
            let Some(resource) = resource else {
                return Some(View::NullSrv {
                    dimension,
                    format,
                    raw,
                });
            };
            return Some(View::SrvBuffer {
                resource,
                format,
                first: b.FirstElement,
                elements: b.NumElements,
                stride: b.StructureByteStride,
                raw,
            });
        }
        let Some(resource) = resource else {
            return Some(View::NullSrv {
                dimension,
                format,
                raw: false,
            });
        };
        let (mips, slices, plane, min_lod) = match dimension {
            ViewDimension::One => {
                let t = d.Anonymous.Texture1D;
                (
                    [t.MostDetailedMip, t.MipLevels],
                    [0, 1],
                    0,
                    t.ResourceMinLODClamp,
                )
            }
            ViewDimension::OneArray => {
                let t = d.Anonymous.Texture1DArray;
                (
                    [t.MostDetailedMip, t.MipLevels],
                    [t.FirstArraySlice, t.ArraySize],
                    0,
                    t.ResourceMinLODClamp,
                )
            }
            ViewDimension::Two => {
                let t = d.Anonymous.Texture2D;
                (
                    [t.MostDetailedMip, t.MipLevels],
                    [0, 1],
                    t.PlaneSlice,
                    t.ResourceMinLODClamp,
                )
            }
            ViewDimension::TwoArray => {
                let t = d.Anonymous.Texture2DArray;
                let slices = [t.FirstArraySlice, t.ArraySize];
                (
                    [t.MostDetailedMip, t.MipLevels],
                    slices,
                    t.PlaneSlice,
                    t.ResourceMinLODClamp,
                )
            }
            ViewDimension::Three => {
                let t = d.Anonymous.Texture3D;
                (
                    [t.MostDetailedMip, t.MipLevels],
                    [0, 1],
                    0,
                    t.ResourceMinLODClamp,
                )
            }
            ViewDimension::Cube => {
                let t = d.Anonymous.TextureCube;
                (
                    [t.MostDetailedMip, t.MipLevels],
                    [0, 6],
                    0,
                    t.ResourceMinLODClamp,
                )
            }
            ViewDimension::CubeArray => {
                let t = d.Anonymous.TextureCubeArray;
                let slices = [t.First2DArrayFace, t.NumCubes];
                (
                    [t.MostDetailedMip, t.MipLevels],
                    slices,
                    0,
                    t.ResourceMinLODClamp,
                )
            }
            ViewDimension::Buffer => return None,
        };
        Some(View::SrvTexture {
            resource,
            format,
            dimension,
            mapping: d.Shader4ComponentMapping,
            mips,
            slices,
            plane,
            min_lod,
        })
    }
}

/// The view an unordered access view description makes of `resource` (none: a null view).
pub fn uav_view(resource: Option<u32>, d: &D3D12_UNORDERED_ACCESS_VIEW_DESC) -> Option<View> {
    let dimension = UAV_DIMENSIONS.iter().find(|x| x.0 == d.ViewDimension)?.1;
    let raw_buffer = dimension == ViewDimension::Buffer
        // SAFETY: a buffer view's member.
        && unsafe { d.Anonymous.Buffer }.Flags.contains(D3D12_BUFFER_UAV_FLAG_RAW);
    let format = if raw_buffer { 0 } else { d.Format.0 as u32 };
    // SAFETY: each arm reads the union's member its dimension names.
    unsafe {
        if dimension == ViewDimension::Buffer {
            let b = d.Anonymous.Buffer;
            let raw = b.Flags.contains(D3D12_BUFFER_UAV_FLAG_RAW);
            let Some(resource) = resource else {
                return Some(View::NullUav {
                    dimension,
                    format,
                    raw,
                });
            };
            return Some(View::UavBuffer {
                resource,
                format,
                first: b.FirstElement,
                elements: b.NumElements,
                stride: b.StructureByteStride,
                raw,
            });
        }
        let Some(resource) = resource else {
            return Some(View::NullUav {
                dimension,
                format,
                raw: false,
            });
        };
        let (mip, slices, plane) = match dimension {
            ViewDimension::One => (d.Anonymous.Texture1D.MipSlice, [0, 1], 0),
            ViewDimension::OneArray => {
                let t = d.Anonymous.Texture1DArray;
                (t.MipSlice, [t.FirstArraySlice, t.ArraySize], 0)
            }
            ViewDimension::Two => {
                let t = d.Anonymous.Texture2D;
                (t.MipSlice, [0, 1], t.PlaneSlice)
            }
            ViewDimension::TwoArray => {
                let t = d.Anonymous.Texture2DArray;
                (t.MipSlice, [t.FirstArraySlice, t.ArraySize], t.PlaneSlice)
            }
            ViewDimension::Three => {
                let t = d.Anonymous.Texture3D;
                (t.MipSlice, [t.FirstWSlice, t.WSize], 0)
            }
            _ => return None,
        };
        Some(View::UavTexture {
            resource,
            format,
            dimension,
            mip,
            slices,
            plane,
        })
    }
}

/// A texture resource's description.
pub fn texture_desc(r: &Resource) -> Option<D3D12_RESOURCE_DESC> {
    let Resource::Texture {
        dimension,
        format,
        width,
        height,
        layers,
        mips,
        uav,
        ..
    } = *r
    else {
        return None;
    };
    Some(D3D12_RESOURCE_DESC {
        Dimension: match dimension {
            TextureDimension::One => D3D12_RESOURCE_DIMENSION_TEXTURE1D,
            TextureDimension::Two => D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            TextureDimension::Three => D3D12_RESOURCE_DIMENSION_TEXTURE3D,
        },
        Alignment: 0,
        Width: width,
        Height: height,
        DepthOrArraySize: u16::try_from(layers).ok()?,
        MipLevels: u16::try_from(mips).ok()?,
        Format: DXGI_FORMAT(format as i32),
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
        Flags: if uav {
            D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS
        } else {
            D3D12_RESOURCE_FLAG_NONE
        },
    })
}

/// The planes of a format: two for a depth format with stencil, one for most.
pub fn planes(device: &ID3D12Device, format: DXGI_FORMAT) -> u32 {
    let mut info = D3D12_FEATURE_DATA_FORMAT_INFO {
        Format: format,
        PlaneCount: 0,
    };
    // SAFETY: the feature's own structure, of its size.
    let asked = unsafe {
        device.CheckFeatureSupport(
            D3D12_FEATURE_FORMAT_INFO,
            (&raw mut info).cast(),
            size_of::<D3D12_FEATURE_DATA_FORMAT_INFO>() as u32,
        )
    };
    if asked.is_err() {
        return 1;
    }
    u32::from(info.PlaneCount.max(1))
}

/// The texture `d` describes, of `planes` planes, without its subresources; none for a
/// buffer or a multisampled texture.
pub fn texture(d: &D3D12_RESOURCE_DESC, uav: bool, planes: u32) -> Option<Resource> {
    let dimension = match d.Dimension {
        D3D12_RESOURCE_DIMENSION_TEXTURE1D => TextureDimension::One,
        D3D12_RESOURCE_DIMENSION_TEXTURE2D => TextureDimension::Two,
        D3D12_RESOURCE_DIMENSION_TEXTURE3D => TextureDimension::Three,
        _ => return None,
    };
    (d.SampleDesc.Count <= 1).then(|| Resource::Texture {
        dimension,
        format: d.Format.0 as u32,
        width: d.Width,
        height: d.Height,
        layers: u32::from(d.DepthOrArraySize),
        mips: u32::from(d.MipLevels),
        planes,
        uav,
        subresources: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout() -> RootLayout {
        RootLayout {
            flags: 0x400 | 0x800,
            parameters: vec![
                Parameter::Constants {
                    register: 0,
                    space: 0,
                    count: 12,
                },
                Parameter::Srv {
                    register: 3,
                    space: 1,
                    flags: 2,
                },
                Parameter::Cbv {
                    register: 4,
                    space: 1,
                    flags: 0,
                },
                Parameter::Uav {
                    register: 5,
                    space: 1,
                    flags: 2,
                },
                Parameter::Table {
                    ranges: vec![
                        Range {
                            kind: RangeKind::Uav,
                            register: 7,
                            space: 1,
                            count: 1,
                            offset: 0,
                            flags: 3,
                        },
                        Range {
                            kind: RangeKind::Srv,
                            register: 0,
                            space: 2,
                            count: 4,
                            offset: 1,
                            flags: 0,
                        },
                    ],
                },
                Parameter::Table {
                    ranges: vec![Range {
                        kind: RangeKind::Sampler,
                        register: 0,
                        space: 3,
                        count: 2,
                        offset: 0,
                        flags: 0,
                    }],
                },
            ],
            static_samplers: vec![StaticSampler {
                register: 0,
                space: 0,
                filter: 0x15,
                address: [1, 3, 4],
                mip_lod_bias: -0.5,
                max_anisotropy: 4,
                comparison: 1,
                border: 2,
                min_lod: 0.0,
                max_lod: f32::MAX,
            }],
            visibility: Vec::new(),
        }
    }

    #[test]
    fn a_root_layout_survives_d3d12s_serializer() {
        let bytes = serialize_root(&layout()).expect("serialized");
        assert_eq!(root_layout(&bytes).expect("read back"), layout());
        let staged = RootLayout {
            visibility: vec![1, 5, 5, 0, 5, 5, 1],
            ..layout()
        };
        let bytes = serialize_root(&staged).expect("serialized");
        assert_eq!(root_layout(&bytes).expect("read back"), staged);
    }

    #[test]
    fn views_survive_their_d3d12_descriptions() {
        let views = [
            View::SrvBuffer {
                resource: 1,
                format: 0,
                first: 4,
                elements: 9,
                stride: 0,
                raw: true,
            },
            View::SrvBuffer {
                resource: 1,
                format: 0,
                first: 2,
                elements: 3,
                stride: 12,
                raw: false,
            },
            View::SrvBuffer {
                resource: 1,
                format: 41,
                first: 2,
                elements: 3,
                stride: 0,
                raw: false,
            },
            View::SrvTexture {
                resource: 2,
                format: 28,
                dimension: ViewDimension::TwoArray,
                mapping: 0x1688,
                mips: [1, 2],
                slices: [3, 4],
                plane: 0,
                min_lod: 0.5,
            },
            View::SrvTexture {
                resource: 2,
                format: 10,
                dimension: ViewDimension::Three,
                mapping: 0x1688,
                mips: [0, u32::MAX],
                slices: [0, 1],
                plane: 0,
                min_lod: 0.0,
            },
            View::UavBuffer {
                resource: 3,
                format: 0,
                first: 0,
                elements: 64,
                stride: 0,
                raw: true,
            },
            View::UavTexture {
                resource: 4,
                format: 2,
                dimension: ViewDimension::Three,
                mip: 1,
                slices: [2, 5],
                plane: 0,
            },
            View::NullSrv {
                dimension: ViewDimension::Two,
                format: 28,
                raw: false,
            },
            View::NullUav {
                dimension: ViewDimension::Buffer,
                format: 0,
                raw: true,
            },
        ];
        for v in views {
            let resource = v.resource();
            let back = srv_desc(&v)
                .and_then(|d| srv_view(resource, &d))
                .or_else(|| uav_desc(&v).and_then(|d| uav_view(resource, &d)));
            assert_eq!(back, Some(v.clone()), "{v:?}");
        }
    }
}

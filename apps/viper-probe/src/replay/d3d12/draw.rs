//! A draw package's own on the device: the stage its variants do not replace, the views of
//! its targets in heaps of their own, what the input assembler reads, the fixed-function
//! state set on the list, and the call. The pipeline is the captured state's
//! (`viper_capture::d3d12::pipeline`), the variant in place of the stage under test.

use viper_capture::{Draw, Manifest, Package, Resource};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;

use super::err;

pub struct Drawn {
    draw: Draw,
    /// The DXIL of the stage the variants do not replace.
    partner: Option<Vec<u8>>,
    /// Whether the stage under test is the pixel stage (else the vertex stage).
    pixel: bool,
    /// The heaps of the target views, alive as long as the views.
    _heaps: Vec<ID3D12DescriptorHeap>,
    rtvs: Vec<D3D12_CPU_DESCRIPTOR_HANDLE>,
    dsv: Option<D3D12_CPU_DESCRIPTOR_HANDLE>,
    vertex_buffers: Vec<(u32, D3D12_VERTEX_BUFFER_VIEW)>,
    index_buffer: Option<D3D12_INDEX_BUFFER_VIEW>,
}

/// The flags a texture needs for what the draw does with it.
pub fn flags(d: &Draw, index: u32) -> D3D12_RESOURCE_FLAGS {
    if d.targets.iter().any(|t| t.resource == Some(index)) {
        return D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET;
    }
    if d.depth.as_ref().is_some_and(|t| t.resource == index) {
        return D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL;
    }
    D3D12_RESOURCE_FLAG_NONE
}

/// Every state a draw reads resource `index` in.
fn read(m: &Manifest, index: u32) -> D3D12_RESOURCE_STATES {
    let shaders =
        D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE | D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE;
    match m.resources[index as usize] {
        Resource::Buffer { .. } => {
            shaders
                | D3D12_RESOURCE_STATE_VERTEX_AND_CONSTANT_BUFFER
                | D3D12_RESOURCE_STATE_INDEX_BUFFER
        }
        Resource::Texture { .. } => shaders,
    }
}

/// The state the draw reads or writes resource `index` in: a target's, the depth target's,
/// an unordered view's, or every reading one.
pub fn state(m: &Manifest, d: &Draw, index: u32) -> D3D12_RESOURCE_STATES {
    if d.targets.iter().any(|t| t.resource == Some(index)) {
        return D3D12_RESOURCE_STATE_RENDER_TARGET;
    }
    if d.depth.as_ref().is_some_and(|t| t.resource == index) {
        if d.writes_depth() {
            return D3D12_RESOURCE_STATE_DEPTH_WRITE;
        }
        return D3D12_RESOURCE_STATE_DEPTH_READ | read(m, index);
    }
    if viper_capture::check::writable(m).contains(&index) {
        return D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
    }
    read(m, index)
}

fn cpu_heap(
    device: &ID3D12Device,
    kind: D3D12_DESCRIPTOR_HEAP_TYPE,
    size: usize,
) -> Result<Option<ID3D12DescriptorHeap>, String> {
    if size == 0 {
        return Ok(None);
    }
    let desc = D3D12_DESCRIPTOR_HEAP_DESC {
        Type: kind,
        NumDescriptors: size as u32,
        Flags: D3D12_DESCRIPTOR_HEAP_FLAG_NONE,
        NodeMask: 0,
    };
    // SAFETY: a valid description.
    unsafe { device.CreateDescriptorHeap(&desc) }
        .map(Some)
        .map_err(err("a heap of target views"))
}

fn start(heap: &ID3D12DescriptorHeap) -> D3D12_CPU_DESCRIPTOR_HANDLE {
    // SAFETY: a plain query on a live heap.
    unsafe { heap.GetCPUDescriptorHandleForHeapStart() }
}

fn address(resource: &ID3D12Resource, offset: u64) -> u64 {
    // SAFETY: a live buffer.
    let start = unsafe { resource.GetGPUVirtualAddress() };
    start + offset
}

impl Drawn {
    /// `d` of `p` on `device`, its resources `made` in the package's order.
    pub fn new(
        device: &ID3D12Device,
        p: &Package,
        d: &Draw,
        made: &[&ID3D12Resource],
    ) -> Result<Drawn, String> {
        let partner = d.partner.as_ref().map(|s| p.blob(&s.dxil)).transpose()?;
        let mut heaps = Vec::new();
        let mut rtvs = Vec::new();
        if let Some(heap) = cpu_heap(device, D3D12_DESCRIPTOR_HEAP_TYPE_RTV, d.targets.len())? {
            // SAFETY: a plain query on a live device.
            let step =
                unsafe { device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_RTV) };
            for (n, t) in d.targets.iter().enumerate() {
                let at = D3D12_CPU_DESCRIPTOR_HANDLE {
                    ptr: start(&heap).ptr + n * step as usize,
                };
                let desc = viper_capture::d3d12::rtv_desc(t);
                let resource = t.resource.map(|r| made[r as usize]);
                // SAFETY: a slot of a live heap; the resource lives as long as the replayer.
                unsafe { device.CreateRenderTargetView(resource, Some(&desc), at) };
                rtvs.push(at);
            }
            heaps.push(heap);
        }
        let mut dsv = None;
        let one = usize::from(d.depth.is_some());
        if let (Some(heap), Some(t)) = (
            cpu_heap(device, D3D12_DESCRIPTOR_HEAP_TYPE_DSV, one)?,
            &d.depth,
        ) {
            let desc = viper_capture::d3d12::dsv_desc(t);
            // SAFETY: the heap's slot; the resource lives as long as the replayer.
            unsafe {
                device.CreateDepthStencilView(made[t.resource as usize], Some(&desc), start(&heap))
            };
            dsv = Some(start(&heap));
            heaps.push(heap);
        }
        let vertex_buffers = (d.vertex_buffers.iter())
            .map(|v| {
                let view = D3D12_VERTEX_BUFFER_VIEW {
                    BufferLocation: address(made[v.resource as usize], v.offset),
                    SizeInBytes: v.bytes,
                    StrideInBytes: v.stride,
                };
                (v.slot, view)
            })
            .collect();
        let index_buffer = d.index_buffer.as_ref().map(|i| D3D12_INDEX_BUFFER_VIEW {
            BufferLocation: address(made[i.resource as usize], i.offset),
            SizeInBytes: i.bytes,
            Format: DXGI_FORMAT(i.format as i32),
        });
        Ok(Drawn {
            draw: d.clone(),
            partner,
            pixel: p.manifest.program.stage == "pixel",
            _heaps: heaps,
            rtvs,
            dsv,
            vertex_buffers,
            index_buffer,
        })
    }

    /// A pipeline of the captured state, `dxil` in place of the stage under test.
    pub fn pipeline(
        &self,
        device: &ID3D12Device,
        root: &ID3D12RootSignature,
        dxil: &[u8],
    ) -> Result<ID3D12PipelineState, String> {
        let state = &self.draw.state;
        let partner = self.partner.as_deref();
        match (self.pixel, partner) {
            (true, Some(vs)) => viper_capture::d3d12::pipeline(device, root, state, vs, Some(dxil)),
            (true, None) => Err("a pixel stage drawn with no vertex stage".to_owned()),
            (false, ps) => viper_capture::d3d12::pipeline(device, root, state, dxil, ps),
        }
    }

    /// What the input assembler reads, the viewports and scissors, the targets, the blend
    /// factor and the stencil reference, set on `list`.
    pub fn bind(&self, list: &ID3D12GraphicsCommandList) {
        let d = &self.draw;
        let viewports: Vec<D3D12_VIEWPORT> = d
            .viewports
            .iter()
            .map(viper_capture::d3d12::viewport_desc)
            .collect();
        let scissors: Vec<RECT> = (d.scissors.iter())
            .map(|&[left, top, right, bottom]| RECT {
                left,
                top,
                right,
                bottom,
            })
            .collect();
        let rtvs = &self.rtvs;
        // SAFETY: an open list; the views, buffers and heaps live as long as the replayer.
        unsafe {
            list.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY(d.topology as i32));
            for (slot, view) in &self.vertex_buffers {
                list.IASetVertexBuffers(*slot, Some(std::slice::from_ref(view)));
            }
            if let Some(view) = &self.index_buffer {
                list.IASetIndexBuffer(Some(view));
            }
            list.RSSetViewports(&viewports);
            list.RSSetScissorRects(&scissors);
            list.OMSetRenderTargets(
                rtvs.len() as u32,
                (!rtvs.is_empty()).then_some(rtvs.as_ptr()),
                false,
                self.dsv.as_ref().map(std::ptr::from_ref),
            );
            list.OMSetBlendFactor(Some(&d.blend_factor));
            list.OMSetStencilRef(d.stencil_ref);
        }
    }

    pub fn call(&self, list: &ID3D12GraphicsCommandList) {
        let c = &self.draw.call;
        // SAFETY: an open list, bound by `bind` and the replayer's `record_bind`.
        unsafe {
            if c.indexed {
                list.DrawIndexedInstanced(
                    c.count,
                    c.instances,
                    c.first,
                    c.base_vertex,
                    c.first_instance,
                );
            } else {
                list.DrawInstanced(c.count, c.instances, c.first, c.first_instance);
            }
        }
    }
}

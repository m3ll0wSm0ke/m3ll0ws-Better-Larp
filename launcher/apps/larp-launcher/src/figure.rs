//! The card's half of a character's preview (`gui::characters_view`): the model with smooth edges in a picture of its own,
//! laid over the glass (`hlsl/figure.hlsl`, built by `tools/build-scene-shader.ps1`). It is made when a preview opens
//! and gone when it closes, so nobody pays for it who is not looking at one.
use crate::{
    gui::characters_view::Shown,
    scene::{barrier, buffer, heap_of},
};
use larp_launcher::charfile::{Model, ModelPoint};
use std::{mem::ManuallyDrop, sync::Arc};
use windows::{
    Win32::{
        Foundation::RECT,
        Graphics::{Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, Direct3D12::*, Dxgi::Common::*},
        Media::{timeBeginPeriod, timeEndPeriod},
    },
    core::{Result, s},
};

const VS: &[u8] = include_bytes!("../dxil/figure_vs.dxil");
const PS: &[u8] = include_bytes!("../dxil/figure_ps.dxil");
const LAY_VS: &[u8] = include_bytes!("../dxil/figure_lay_vs.dxil");
const LAY_PS: &[u8] = include_bytes!("../dxil/figure_lay_ps.dxil");
const SAMPLES: u32 = 4;
const COLOR: DXGI_FORMAT = DXGI_FORMAT_R8G8B8A8_UNORM_SRGB;
const DEPTH: DXGI_FORMAT = DXGI_FORMAT_D32_FLOAT;
/// From the eye to the model's middle, m, and how far the view looks down.
const AWAY: f32 = 5.5;
const LEAN: f32 = 0.09;

/// As the shader reads them.
#[repr(C)]
#[derive(Clone, Copy)]
struct Raw {
    turn: [f32; 2],
    lean: [f32; 2],
    scale: [f32; 2],
    middle: f32,
    away: f32,
    corner: [f32; 2],
    shown: f32,
    reach: f32,
    pad: [f32; 4],
}
/// How far across and up the model is ever seen from the picture's middle, at a scale of 1, however it is turned.
fn extent(model: &Model) -> [f32; 2] {
    let (middle, (down, level)) = ((model.top + model.foot) * 0.5, LEAN.sin_cos());
    let mut most = [0.01f32; 2];
    for p in &model.points {
        let (r, z) = (p.at[0].hypot(p.at[1]), p.at[2] - middle);
        // The widest its way around looks, and the highest: where it is nearest to the eye or farthest from it.
        let axis = AWAY - z * down;
        most[0] = most[0].max(r / (axis * axis - r * r * level * level).max(0.25).sqrt());
        for toward in [-r, r] {
            most[1] = most[1].max(((z * level - toward * down) / (AWAY - toward * level - z * down).max(0.5)).abs());
        }
    }
    most
}
/// Fits the model, however it is turned, into a picture of `w` x `h`.
fn raw(model: &Model, most: [f32; 2], shown: &Shown, [x, y, w, h]: [i32; 4]) -> Raw {
    let tall = (model.top - model.foot).max(0.1) * 0.5;
    let unit = (w as f32 / most[0]).min(h as f32 / most[1]) * 0.98;
    Raw {
        turn: [shown.turn.cos(), shown.turn.sin()],
        lean: [LEAN.cos(), LEAN.sin()],
        scale: [unit / w as f32, unit / h as f32],
        middle: (model.top + model.foot) * 0.5,
        away: AWAY,
        corner: [x as f32, y as f32],
        shown: shown.shown,
        reach: tall.hypot(model.around) + 0.05,
        pad: [0.; 4],
    }
}

struct Mesh {
    of: Arc<Model>,
    extent: [f32; 2],
    buffer: ID3D12Resource,
    /// Its copy for the card, until the card has read it: every frame is waited for, so until the next one.
    staging: Option<ID3D12Resource>,
}
struct Picture {
    size: (u32, u32),
    smooth: ID3D12Resource,
    depth: ID3D12Resource,
    plain: ID3D12Resource,
}
/// Windows keeps short waits exact while this is there; otherwise the turning would stutter between 15 and 31 ms.
struct Exact;
impl Exact {
    fn new() -> Self {
        // SAFETY: undone in `drop`.
        unsafe { timeBeginPeriod(1) };
        Self
    }
}
impl Drop for Exact {
    fn drop(&mut self) {
        // SAFETY: as begun in `new`.
        unsafe { timeEndPeriod(1) };
    }
}
pub struct FigureRenderer {
    _exact: Exact,
    root: ID3D12RootSignature,
    draw: ID3D12PipelineState,
    lay: ID3D12PipelineState,
    rtv: ID3D12DescriptorHeap,
    dsv: ID3D12DescriptorHeap,
    srv: ID3D12DescriptorHeap,
    mesh: Option<Mesh>,
    picture: Option<Picture>,
}

fn texture(device: &ID3D12Device, (w, h): (u32, u32), format: DXGI_FORMAT, samples: u32, flags: D3D12_RESOURCE_FLAGS, state: D3D12_RESOURCE_STATES, clear: Option<D3D12_CLEAR_VALUE>) -> Result<ID3D12Resource> {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: w.into(),
        Height: h,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: samples, Quality: 0 },
        Flags: flags,
        ..Default::default()
    };
    let mut made = None;
    // SAFETY: a plain texture of the described kind.
    unsafe { device.CreateCommittedResource(&heap_of(D3D12_HEAP_TYPE_DEFAULT), D3D12_HEAP_FLAG_NONE, &desc, state, clear.as_ref().map(|c| c as *const _), &mut made)? };
    made.ok_or_else(windows::core::Error::empty)
}

impl FigureRenderer {
    pub fn new(device: &ID3D12Device) -> Result<Self> {
        let code = |b: &[u8]| D3D12_SHADER_BYTECODE { pShaderBytecode: b.as_ptr().cast(), BytecodeLength: b.len() };
        let element = |name, format, at| D3D12_INPUT_ELEMENT_DESC { SemanticName: name, Format: format, AlignedByteOffset: at, InputSlotClass: D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, ..Default::default() };
        let layout = [
            element(s!("POSITION"), DXGI_FORMAT_R32G32B32_FLOAT, 0),
            element(s!("NORMAL"), DXGI_FORMAT_R8G8B8A8_SNORM, 12),
            element(s!("COLOR"), DXGI_FORMAT_R8G8B8A8_UNORM, 16),
        ];
        let heap = |kind, flags| -> Result<ID3D12DescriptorHeap> {
            // SAFETY: a heap of one descriptor.
            unsafe { device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC { Type: kind, NumDescriptors: 1, Flags: flags, NodeMask: 0 }) }
        };
        // SAFETY: descriptions of the shaders' own root signature; everything pointed to outlives the calls.
        unsafe {
            let root: ID3D12RootSignature = device.CreateRootSignature(0, VS)?;
            let mut blend = D3D12_BLEND_DESC::default();
            blend.RenderTarget[0].RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL.0 as u8;
            let mut formats = [DXGI_FORMAT(0); 8];
            formats[0] = COLOR;
            let mut desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&root),
                VS: code(VS),
                PS: code(PS),
                BlendState: blend,
                SampleMask: u32::MAX,
                RasterizerState: D3D12_RASTERIZER_DESC { FillMode: D3D12_FILL_MODE_SOLID, CullMode: D3D12_CULL_MODE_NONE, DepthClipEnable: true.into(), MultisampleEnable: true.into(), ..Default::default() },
                DepthStencilState: D3D12_DEPTH_STENCIL_DESC { DepthEnable: true.into(), DepthWriteMask: D3D12_DEPTH_WRITE_MASK_ALL, DepthFunc: D3D12_COMPARISON_FUNC_LESS, ..Default::default() },
                InputLayout: D3D12_INPUT_LAYOUT_DESC { pInputElementDescs: layout.as_ptr(), NumElements: layout.len() as u32 },
                PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
                NumRenderTargets: 1,
                RTVFormats: formats,
                DSVFormat: DEPTH,
                SampleDesc: DXGI_SAMPLE_DESC { Count: SAMPLES, Quality: 0 },
                ..Default::default()
            };
            let draw = device.CreateGraphicsPipelineState(&desc)?;
            // The picture holds light times cover already, so it is only added to what it leaves of the glass.
            let over = &mut desc.BlendState.RenderTarget[0];
            over.BlendEnable = true.into();
            (over.SrcBlend, over.DestBlend, over.BlendOp) = (D3D12_BLEND_ONE, D3D12_BLEND_INV_SRC_ALPHA, D3D12_BLEND_OP_ADD);
            (over.SrcBlendAlpha, over.DestBlendAlpha, over.BlendOpAlpha) = (D3D12_BLEND_ONE, D3D12_BLEND_INV_SRC_ALPHA, D3D12_BLEND_OP_ADD);
            (desc.VS, desc.PS) = (code(LAY_VS), code(LAY_PS));
            (desc.DepthStencilState, desc.InputLayout, desc.DSVFormat) = Default::default();
            desc.RasterizerState.MultisampleEnable = false.into();
            desc.SampleDesc.Count = 1;
            let lay = device.CreateGraphicsPipelineState(&desc)?;
            Ok(Self {
                _exact: Exact::new(),
                root,
                draw,
                lay,
                rtv: heap(D3D12_DESCRIPTOR_HEAP_TYPE_RTV, D3D12_DESCRIPTOR_HEAP_FLAG_NONE)?,
                dsv: heap(D3D12_DESCRIPTOR_HEAP_TYPE_DSV, D3D12_DESCRIPTOR_HEAP_FLAG_NONE)?,
                srv: heap(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE)?,
                mesh: None,
                picture: None,
            })
        }
    }

    /// The model on the card: points, then the triangles' numbers, in one buffer.
    fn bring(&mut self, device: &ID3D12Device, list: &ID3D12GraphicsCommandList, model: &Arc<Model>) -> Result<()> {
        if let Some(m) = &mut self.mesh
            && Arc::ptr_eq(&m.of, model)
        {
            m.staging = None;
            return Ok(());
        }
        let (points, tris) = (size_of_val(&model.points[..]), size_of_val(&model.tris[..]));
        let bytes = (points + tris) as u64;
        let staging = buffer(device, bytes)?;
        let mut desc = D3D12_RESOURCE_DESC::default();
        let mut made: Option<ID3D12Resource> = None;
        // SAFETY: both buffers hold `bytes`; the parts are plain numbers laid behind each other.
        unsafe {
            desc.clone_from(&staging.GetDesc());
            let mut p = std::ptr::null_mut();
            staging.Map(0, None, Some(&mut p))?;
            std::ptr::copy_nonoverlapping(model.points.as_ptr().cast::<u8>(), p.cast(), points);
            std::ptr::copy_nonoverlapping(model.tris.as_ptr().cast::<u8>(), p.cast::<u8>().add(points), tris);
            staging.Unmap(0, None);
            device.CreateCommittedResource(&heap_of(D3D12_HEAP_TYPE_DEFAULT), D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COMMON, None, &mut made)?;
            let buffer = made.ok_or_else(windows::core::Error::empty)?;
            // (A buffer becomes a copy's target by itself.)
            list.CopyBufferRegion(&buffer, 0, &staging, 0, bytes);
            list.ResourceBarrier(&[barrier(&buffer, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_VERTEX_AND_CONSTANT_BUFFER | D3D12_RESOURCE_STATE_INDEX_BUFFER)]);
            self.mesh = Some(Mesh { of: model.clone(), extent: extent(model), buffer, staging: Some(staging) });
        }
        Ok(())
    }
    fn resize(&mut self, device: &ID3D12Device, size: (u32, u32)) -> Result<()> {
        if self.picture.as_ref().is_some_and(|p| p.size == size) {
            return Ok(());
        }
        self.picture = None;
        let color = D3D12_CLEAR_VALUE { Format: COLOR, Anonymous: D3D12_CLEAR_VALUE_0 { Color: [0.; 4] } };
        let far = D3D12_CLEAR_VALUE { Format: DEPTH, Anonymous: D3D12_CLEAR_VALUE_0 { DepthStencil: D3D12_DEPTH_STENCIL_VALUE { Depth: 1., Stencil: 0 } } };
        let smooth = texture(device, size, COLOR, SAMPLES, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, D3D12_RESOURCE_STATE_RENDER_TARGET, Some(color))?;
        let depth = texture(device, size, DEPTH, SAMPLES, D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL, D3D12_RESOURCE_STATE_DEPTH_WRITE, Some(far))?;
        let plain = texture(device, size, COLOR, 1, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE, None)?;
        // SAFETY: the last frame is finished, so its descriptors may be rewritten.
        unsafe {
            device.CreateRenderTargetView(&smooth, None, self.rtv.GetCPUDescriptorHandleForHeapStart());
            device.CreateDepthStencilView(&depth, None, self.dsv.GetCPUDescriptorHandleForHeapStart());
            device.CreateShaderResourceView(&plain, None, self.srv.GetCPUDescriptorHandleForHeapStart());
        }
        self.picture = Some(Picture { size, smooth, depth, plain });
        Ok(())
    }

    /// Records the character onto `target`, a render target already in that state. The last frame must be finished on
    /// the card.
    pub fn record(&mut self, device: &ID3D12Device, list: &ID3D12GraphicsCommandList, target: D3D12_CPU_DESCRIPTOR_HANDLE, (w, h): (u32, u32), shown: &Shown) -> Result<()> {
        // Whole pixels, inside the window.
        let [l, t, r, b] = shown.rect.map(|v| v.round() as i32);
        let (l, t, r, b) = (l.max(0), t.max(0), r.min(w as i32), b.min(h as i32));
        if r - l < 8 || b - t < 8 || shown.model.tris.is_empty() {
            return Ok(());
        }
        let size = ((r - l) as u32, (b - t) as u32);
        self.bring(device, list, &shown.model)?;
        self.resize(device, size)?;
        let (Some(mesh), Some(picture)) = (&self.mesh, &self.picture) else { return Ok(()) };
        let raw = raw(&shown.model, mesh.extent, shown, [l, t, r - l, b - t]);
        let points = size_of_val(&shown.model.points[..]) as u32;
        // SAFETY: everything recorded lives in `self` until the frame is done; the constants are as the shader reads them.
        unsafe {
            let (rtv, dsv) = (self.rtv.GetCPUDescriptorHandleForHeapStart(), self.dsv.GetCPUDescriptorHandleForHeapStart());
            list.SetDescriptorHeaps(&[Some(self.srv.clone())]);
            list.SetGraphicsRootSignature(&self.root);
            list.SetGraphicsRoot32BitConstants(0, (size_of::<Raw>() / 4) as u32, (&raw const raw).cast(), 0);
            list.SetGraphicsRootDescriptorTable(1, self.srv.GetGPUDescriptorHandleForHeapStart());
            list.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            list.OMSetRenderTargets(1, Some(&rtv), false, Some(&dsv));
            list.ClearRenderTargetView(rtv, &[0.; 4], None);
            list.ClearDepthStencilView(dsv, D3D12_CLEAR_FLAG_DEPTH, 1., 0, None);
            list.RSSetViewports(&[D3D12_VIEWPORT { Width: size.0 as f32, Height: size.1 as f32, MaxDepth: 1., ..Default::default() }]);
            list.RSSetScissorRects(&[RECT { left: 0, top: 0, right: r - l, bottom: b - t }]);
            list.SetPipelineState(&self.draw);
            let at = mesh.buffer.GetGPUVirtualAddress();
            list.IASetVertexBuffers(0, Some(&[D3D12_VERTEX_BUFFER_VIEW { BufferLocation: at, SizeInBytes: points, StrideInBytes: size_of::<ModelPoint>() as u32 }]));
            list.IASetIndexBuffer(Some(&D3D12_INDEX_BUFFER_VIEW { BufferLocation: at + u64::from(points), SizeInBytes: size_of_val(&shown.model.tris[..]) as u32, Format: DXGI_FORMAT_R32_UINT }));
            list.DrawIndexedInstanced(shown.model.tris.len() as u32, 1, 0, 0, 0);

            list.ResourceBarrier(&[
                barrier(&picture.smooth, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_RESOLVE_SOURCE),
                barrier(&picture.plain, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_RESOLVE_DEST),
            ]);
            list.ResolveSubresource(&picture.plain, 0, &picture.smooth, 0, COLOR);
            list.ResourceBarrier(&[
                barrier(&picture.smooth, D3D12_RESOURCE_STATE_RESOLVE_SOURCE, D3D12_RESOURCE_STATE_RENDER_TARGET),
                barrier(&picture.plain, D3D12_RESOURCE_STATE_RESOLVE_DEST, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE),
            ]);
            list.OMSetRenderTargets(1, Some(&target), false, None);
            list.RSSetViewports(&[D3D12_VIEWPORT { Width: w as f32, Height: h as f32, MaxDepth: 1., ..Default::default() }]);
            list.RSSetScissorRects(&[RECT { left: l, top: t, right: r, bottom: b }]);
            list.SetPipelineState(&self.lay);
            list.DrawInstanced(3, 1, 0, 0);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_shaders_are_signed_and_agree_with_the_constants() {
        for b in [VS, PS, LAY_VS, LAY_PS] {
            assert!(larp_ui_d3d12::shaders::is_signed_dxil(b));
        }
        assert_eq!(larp_ui_d3d12::shaders::root_signature(VS), larp_ui_d3d12::shaders::root_signature(LAY_VS));
        assert_eq!((size_of::<Raw>(), size_of::<ModelPoint>()), (64, 20));
    }
    /// However it is turned, all of it is in the picture.
    #[test]
    fn every_turn_fits() {
        for (around, foot, top) in [(0.67f32, -1.01f32, 1.06f32), (1.4, -1., 0.9), (0.2, -1., 1.2)] {
            // Feet and head on the line it turns around, hands far out at the given height.
            let hand = 0.2;
            let points = [(0.1, foot), (0.1, top), (around, hand)].map(|(r, z)| ModelPoint { at: [r, 0., z], normal: [0; 4], color: [0; 4] });
            let model = Arc::new(Model { points: points.to_vec(), tris: vec![], foot, top, around });
            for size in [[0, 0, 416, 420], [0, 0, 300, 700], [0, 0, 900, 200]] {
                let r = raw(&model, extent(&model), &Shown { model: model.clone(), rect: [0.; 4], turn: 0., shown: 1., over: false }, size);
                let mut most = 0f32;
                for k in 0..64 {
                    let a = k as f32 * std::f32::consts::TAU / 64.;
                    for p in points {
                        let (around, z) = (p.at[0], p.at[2] - r.middle);
                        let toward = around * a.cos();
                        let w = r.away - (toward * r.lean[0] + z * r.lean[1]);
                        let at = [around * a.sin() * r.scale[0] / w, (z * r.lean[0] - toward * r.lean[1]) * r.scale[1] / w];
                        most = most.max(at[0].abs()).max(at[1].abs());
                    }
                }
                assert!((0.9..=1.).contains(&most), "{around} {size:?}: {most}");
            }
        }
    }
}

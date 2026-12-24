//! The card's half of `gui::scenery`: the picture, the change to the next one and the glass, drawn in one triangle
//! before the interface (`hlsl/scene.hlsl`, built by `tools/build-scene-shader.ps1`). A new picture is copied for the
//! card on a thread of its own; the drawing thread only records the copy.
use crate::gui::scenery::{Level, MAX_PIECES, Picture, Pixels, Scene, Slides};
use anyhow::{Context, Result};
use larp_ui::raster::Image;
use std::{
    collections::HashMap,
    mem::ManuallyDrop,
    sync::{Arc, atomic::Ordering, mpsc},
};
use windows::Win32::{
    Foundation::RECT,
    Graphics::{Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, Direct3D12::*, Dxgi::Common::*},
};

const VS: &[u8] = include_bytes!("../dxil/scene_vs.dxil");
const PS: &[u8] = include_bytes!("../dxil/scene_ps.dxil");
/// The title's letters as distances (`tools/make-title-sdf.py`).
const LETTERS: &[u8] = include_bytes!("../dxil/title_sdf.png");
const COPIES: usize = 3;
const VIEWS: usize = 2 * COPIES + 1;
/// Pictures on the card at once: the one in front, the next, and one still going.
const SLOTS: usize = 3;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct RawPiece {
    rect: [f32; 4],
    shape: [f32; 4],
    glow: [f32; 4],
    stops: [[f32; 4]; 3],
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Raw {
    viewport: [f32; 2],
    unit: f32,
    fade: f32,
    place: [[f32; 4]; 2],
    dark_left: [f32; 4],
    dark_low: [f32; 4],
    tint: [f32; 4],
    pieces: [u32; 4],
    piece: [RawPiece; MAX_PIECES],
    title: [[[f32; 4]; 4]; 3],
}
const RAW_BYTES: u64 = (size_of::<Raw>() as u64).next_multiple_of(256);

/// Textures and their filled staging buffer, made on another thread.
struct Sent {
    textures: [ID3D12Resource; COPIES],
    staging: ID3D12Resource,
    places: [D3D12_PLACED_SUBRESOURCE_FOOTPRINT; COPIES],
}
// SAFETY: D3D12 devices and resources are free-threaded; each is used by one thread at a time.
unsafe impl Send for Sent {}
struct Device(ID3D12Device);
// SAFETY: as above.
unsafe impl Send for Device {}

struct Slot {
    textures: [ID3D12Resource; COPIES],
}

pub struct SceneRenderer {
    root: ID3D12RootSignature,
    pso: ID3D12PipelineState,
    letters: ID3D12Resource,
    constants: ID3D12Resource,
    mapped: *mut u8,
    heap: ID3D12DescriptorHeap,
    step: u32,
    slots: HashMap<u64, Slot>,
    coming: HashMap<u64, mpsc::Receiver<windows::core::Result<Sent>>>,
    /// Kept until the card has read them; every frame is waited for, so until the next one.
    done: Vec<ID3D12Resource>,
}

pub(crate) fn heap_of(kind: D3D12_HEAP_TYPE) -> D3D12_HEAP_PROPERTIES {
    D3D12_HEAP_PROPERTIES { Type: kind, ..Default::default() }
}
pub(crate) fn buffer(device: &ID3D12Device, bytes: u64) -> windows::core::Result<ID3D12Resource> {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: bytes,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        ..Default::default()
    };
    let mut made = None;
    // SAFETY: a plain upload buffer.
    unsafe {
        device.CreateCommittedResource(&heap_of(D3D12_HEAP_TYPE_UPLOAD), D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_GENERIC_READ, None, &mut made)?
    };
    made.ok_or_else(windows::core::Error::empty)
}
fn send(device: &ID3D12Device, pixels: &Pixels) -> windows::core::Result<Sent> {
    let images: [&Image; COPIES] = [&pixels.sharp, &pixels.near, &pixels.soft];
    let descs = images.map(|i| D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: i.width as u64,
        Height: i.height,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: DXGI_FORMAT_R8G8B8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        ..Default::default()
    });
    let mut places = [D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default(); COPIES];
    let mut end = 0u64;
    let mut textures = vec![];
    // SAFETY: resources of the sizes the device itself gives, written inside their bounds.
    unsafe {
        for (desc, place) in descs.iter().zip(&mut places) {
            let mut total = 0;
            end = end.next_multiple_of(D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT as u64);
            device.GetCopyableFootprints(desc, 0, 1, end, Some(place), None, None, Some(&mut total));
            end += total;
            let mut made: Option<ID3D12Resource> = None;
            device.CreateCommittedResource(&heap_of(D3D12_HEAP_TYPE_DEFAULT), D3D12_HEAP_FLAG_NONE, desc, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut made)?;
            textures.push(made.ok_or_else(windows::core::Error::empty)?);
        }
        let staging = buffer(device, end)?;
        let mut p = std::ptr::null_mut();
        staging.Map(0, None, Some(&mut p))?;
        for (image, place) in images.iter().zip(&places) {
            let row = image.width as usize * 4;
            for (y, line) in image.rgba.chunks_exact(row).enumerate() {
                let to = p.cast::<u8>().add(place.Offset as usize + y * place.Footprint.RowPitch as usize);
                std::ptr::copy_nonoverlapping(line.as_ptr(), to, row);
            }
        }
        staging.Unmap(0, None);
        let Ok(textures) = textures.try_into() else { return Err(windows::core::Error::empty()) };
        Ok(Sent { textures, staging, places })
    }
}
pub(crate) fn barrier(res: &ID3D12Resource, before: D3D12_RESOURCE_STATES, after: D3D12_RESOURCE_STATES) -> D3D12_RESOURCE_BARRIER {
    D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                // SAFETY: borrowed for the call that reads it.
                pResource: unsafe { std::mem::transmute_copy(res) },
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: before,
                StateAfter: after,
            }),
        },
    }
}

impl SceneRenderer {
    pub fn new(gpu: &mut larp_ui_d3d12::device::Gpu) -> Result<Self> {
        let device = &gpu.device.clone();
        let sdf = image::load_from_memory(LETTERS).context("The title picture")?.to_rgba8();
        let sdf = Image { width: sdf.width(), height: sdf.height(), rgba: sdf.into_raw() };
        let letters = larp_ui_d3d12::renderer::Background::upload_for_shader(gpu, &sdf)?;
        let code = |b: &[u8]| D3D12_SHADER_BYTECODE { pShaderBytecode: b.as_ptr().cast(), BytecodeLength: b.len() };
        // SAFETY: descriptions of the shader's own root signature and of plain resources.
        unsafe {
            let root: ID3D12RootSignature = device.CreateRootSignature(0, VS)?;
            let mut blend = D3D12_BLEND_DESC::default();
            blend.RenderTarget[0].RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL.0 as u8;
            let mut formats = [DXGI_FORMAT(0); 8];
            formats[0] = DXGI_FORMAT_R8G8B8A8_UNORM_SRGB;
            let pso = device.CreateGraphicsPipelineState(&D3D12_GRAPHICS_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&root),
                VS: code(VS),
                PS: code(PS),
                BlendState: blend,
                SampleMask: u32::MAX,
                RasterizerState: D3D12_RASTERIZER_DESC { FillMode: D3D12_FILL_MODE_SOLID, CullMode: D3D12_CULL_MODE_NONE, DepthClipEnable: true.into(), ..Default::default() },
                PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
                NumRenderTargets: 1,
                RTVFormats: formats,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                ..Default::default()
            })?;
            let constants = buffer(device, RAW_BYTES)?;
            let mut p = std::ptr::null_mut();
            constants.Map(0, None, Some(&mut p))?;
            // The six the shader reads, written anew for each frame.
            let heap = device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                NumDescriptors: VIEWS as u32,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            })?;
            Ok(Self {
                root,
                pso,
                letters,
                constants,
                mapped: p.cast(),
                heap,
                step: device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV),
                slots: HashMap::new(),
                coming: HashMap::new(),
                done: vec![],
            })
        }
    }

    /// Starts or finishes a picture's way to the card. True once it is there.
    fn bring(&mut self, device: &ID3D12Device, list: &ID3D12GraphicsCommandList, picture: &Arc<Picture>, now: bool) -> Result<bool> {
        if self.slots.contains_key(&picture.id) {
            return Ok(true);
        }
        if !self.coming.contains_key(&picture.id) {
            let Some(pixels) = picture.pixels.lock().unwrap_or_else(|e| e.into_inner()).take() else {
                // Its pixels went to a card that is gone.
                return Ok(false);
            };
            let (tx, rx) = mpsc::channel();
            let to = Device(device.clone());
            if now {
                let _ = tx.send(send(&to.0, &pixels));
            } else {
                std::thread::spawn(move || {
                    let to = to;
                    let _ = tx.send(send(&to.0, &pixels));
                });
            }
            self.coming.insert(picture.id, rx);
        }
        let sent = match self.coming[&picture.id].try_recv() {
            Ok(sent) => sent?,
            Err(mpsc::TryRecvError::Empty) => return Ok(false),
            Err(e) => return Err(e.into()),
        };
        self.coming.remove(&picture.id);
        // SAFETY: the footprints are those the copies were laid out with; the staging buffer is kept past the frame.
        unsafe {
            for (texture, place) in sent.textures.iter().zip(&sent.places) {
                let to = D3D12_TEXTURE_COPY_LOCATION {
                    pResource: std::mem::transmute_copy(texture),
                    Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                    Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
                };
                let from = D3D12_TEXTURE_COPY_LOCATION {
                    pResource: std::mem::transmute_copy(&sent.staging),
                    Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                    Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: *place },
                };
                list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
            }
            let ready = sent.textures.each_ref().map(|t| barrier(t, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE));
            list.ResourceBarrier(&ready);
        }
        self.done.push(sent.staging);
        self.slots.insert(picture.id, Slot { textures: sent.textures });
        picture.ready.store(true, Ordering::Release);
        Ok(true)
    }

    /// Records the whole background into `target`, a render target already in that state. The last frame must be
    /// finished on the card.
    #[allow(clippy::too_many_arguments)]
    pub fn record(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        rtv: D3D12_CPU_DESCRIPTOR_HANDLE,
        (w, h): (u32, u32),
        slides: &Slides,
        scene: &Scene,
        places: [[f32; 4]; 2],
        at_once: bool,
    ) -> Result<()> {
        self.done.clear();
        let front = slides.now.clone().context("No picture")?;
        let here = self.bring(device, list, &front, true)?;
        let next = match &slides.next {
            Some(n) => self.bring(device, list, n, at_once)?.then(|| n.id),
            None => None,
        };
        let keep = [Some(front.id), slides.next.as_ref().map(|n| n.id)];
        self.slots.retain(|id, _| keep.contains(&Some(*id)));
        self.coming.retain(|id, _| keep.contains(&Some(*id)));
        debug_assert!(self.slots.len() <= SLOTS);
        let ids = [here.then_some(front.id), next.or(here.then_some(front.id))];
        // SAFETY: the card is done with the last frame, so its descriptors and constants may be rewritten.
        unsafe {
            let srv = D3D12_SHADER_RESOURCE_VIEW_DESC {
                Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
                Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_SRV { MipLevels: 1, ..Default::default() } },
            };
            let start = self.heap.GetCPUDescriptorHandleForHeapStart();
            for (p, id) in ids.iter().enumerate() {
                let slot = id.and_then(|id| self.slots.get(&id));
                for c in 0..COPIES {
                    let to = D3D12_CPU_DESCRIPTOR_HANDLE { ptr: start.ptr + (p * COPIES + c) * self.step as usize };
                    device.CreateShaderResourceView(slot.map(|s| &s.textures[c]), Some(&srv), to);
                }
            }
            let to = D3D12_CPU_DESCRIPTOR_HANDLE { ptr: start.ptr + 2 * COPIES * self.step as usize };
            device.CreateShaderResourceView(&self.letters, Some(&srv), to);
            let bend = if scene.level == Level::Full { 1. } else { 0. };
            let mut raw = Raw {
                viewport: [w as f32, h as f32],
                unit: scene.unit,
                fade: if next.is_some() { slides.mix() } else { 0. },
                place: places,
                dark_left: [scene.dark.left[0], scene.dark.left[1].max(1.), scene.dark.left[2], scene.dark.all],
                dark_low: [scene.dark.low[0], scene.dark.low[1].max(1.), scene.dark.low[2], 0.],
                tint: [0x17 as f32 / 255., 0x13 as f32 / 255., 0x2b as f32 / 255., bend],
                pieces: [scene.pieces.len().min(MAX_PIECES) as u32, scene.titles.len().min(3) as u32, 0, 0],
                ..Default::default()
            };
            for (to, g) in raw.piece.iter_mut().zip(&scene.pieces) {
                let (stops, strength) = g.fill.unwrap_or_default();
                *to = RawPiece {
                    rect: g.rect,
                    shape: [g.radius, g.tint, g.shown, g.glow],
                    glow: [g.glow_at[0], g.glow_at[1], g.glow_at[2], g.rim],
                    stops: stops.map(|[r, gr, b]| [r, gr, b, strength]),
                };
            }
            for (to, t) in raw.title.iter_mut().zip(&scene.titles) {
                *to = [t.rect, t.part, t.more, t.color];
            }
            std::ptr::copy_nonoverlapping((&raw const raw).cast::<u8>(), self.mapped, size_of::<Raw>());
            list.SetDescriptorHeaps(&[Some(self.heap.clone())]);
            list.SetGraphicsRootSignature(&self.root);
            list.SetPipelineState(&self.pso);
            list.SetGraphicsRootConstantBufferView(0, self.constants.GetGPUVirtualAddress());
            list.SetGraphicsRootDescriptorTable(1, self.heap.GetGPUDescriptorHandleForHeapStart());
            list.OMSetRenderTargets(1, Some(&rtv), false, None);
            list.RSSetViewports(&[D3D12_VIEWPORT { Width: w as f32, Height: h as f32, MaxDepth: 1., ..Default::default() }]);
            list.RSSetScissorRects(&[RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 }]);
            list.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            list.DrawInstanced(3, 1, 0, 0);
        }
        Ok(())
    }

    /// Whether a picture is on its way to the card.
    pub fn busy(&self) -> bool {
        !self.coming.is_empty()
    }
    /// The game runs: nothing stays on the card. The caller has waited for the last frame.
    pub fn empty(&mut self) {
        self.slots.clear();
        self.coming.clear();
        self.done.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_shaders_are_signed_and_carry_their_root_signature() {
        for b in [VS, PS] {
            assert!(larp_ui_d3d12::shaders::is_signed_dxil(b));
        }
        assert!(larp_ui_d3d12::shaders::root_signature(VS).is_some());
        // As the shader lays it out: 2 rows, 2 places, 3 rows, the count, then the pieces of 6 rows and three titles of 4.
        assert_eq!(size_of::<Raw>(), 16 * (1 + 2 + 3 + 1 + 6 * MAX_PIECES + 3 * 4));
    }
}

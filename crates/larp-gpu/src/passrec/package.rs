//! The shader capture (the `capture` feature, part of `diagnostics`): dispatch packages
//! (`LARP_RECORD=<hash>:p`). The first dispatches of a
//! watched compute program are written as `viper.dispatch/1` packages (`viper-capture`)
//! that `viper-probe replay` runs again outside the game: the host DXIL and root
//! signature, the root arguments as the host list has them, every view-heap slot the
//! dispatch reaches through its roots, remapped tables, and direct title heap accesses,
//! and a copy of their bytes before the dispatch and, for what it may write, after it.
//! An indirect dispatch of one record is packaged with the groups its record holds, read
//! back right before the execution reads them (`capture.indirect`).
//!
//! The views are described as the layer made them: each write of a host descriptor is
//! noted ([`note_srv`] and its kin) while a program is watched so, with the resource a
//! list's own slot holds ([`note_held`]). A slot the dispatch reaches that was made
//! otherwise, a program that reads title memory by address or traces structures, an
//! unresolved title heap index, a root view in no known buffer: the package is not
//! written, and the log says why. What became of each watched program, frame by frame, is
//! said by [`outcomes`]. Packages go under `LARP_RECORD_PACKAGES_DIR` (else `packages/`
//! beside the run's other records), never inside a git work tree; they never leave the PC.
//! `LARP_RECORD=<hash>:a` audits the CPU preflight on up to twelve distinct frames without copies.
//! `LARP_RECORD=<hash>:pa` collects the same diagnostics on a refused capture.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use viper_capture::capture::{Copied, Rows};
use viper_capture::{
    Argument, DRAW_SCHEMA, HeapSampler, HeapView, Manifest, Parameter, Program, Resource, SCHEMA, SamplerHeap, Span,
    Subresource, Translation, View, ViewDimension, ViewHeap,
};
use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

use super::{ALIGN, GIVE_UP, PackageMode, lock};
use crate::descriptor::host::HostHeap;
use crate::host::HostList;
use crate::pipeline::host::{HostPipeline, Stage};
use crate::resource::HostTexture;
use crate::texevents::Hosted;

#[cfg(test)]
mod autolab_producer_tests;
#[cfg(test)]
mod binding_matrix_tests;
#[cfg(test)]
mod draw_output_tests;
mod draws;
mod audit;
pub(crate) mod dependencies;
pub(crate) mod descriptor_stamps;
mod feedback;
mod gameplay;
#[cfg(test)]
mod event_copy_tests;
#[cfg(test)]
mod layout_submission_tests;
#[cfg(test)]
mod depth_read_tests;
#[cfg(test)]
mod texture_output_tests;
mod outcomes;
mod prelude;

pub(crate) use draws::{Attached, DrawBound};
pub(crate) use outcomes::Kind;
pub(crate) use prelude::prepare_prelude;

// ----------------------------------------------------------------------------
// The notes of host descriptors

/// A host descriptor as the layer wrote it: its COM pointer, exact texture owner when
/// known, and description (none: the default view).
#[derive(Clone)]
pub(crate) enum Noted {
    Srv(usize, Option<Weak<HostTexture>>, Option<D3D12_SHADER_RESOURCE_VIEW_DESC>),
    EventSrv(usize, Weak<Hosted>, D3D12_SHADER_RESOURCE_VIEW_DESC),
    Uav(usize, Option<Weak<HostTexture>>, Option<D3D12_UNORDERED_ACCESS_VIEW_DESC>),
    Cbv(usize, u64, u32),
    NullCbv,
    Sampler(D3D12_SAMPLER_DESC),
}

static NOTES: Mutex<Option<HashMap<usize, Noted>>> = Mutex::new(None);

pub(crate) fn watching() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    !gameplay::ended() && *ON.get_or_init(|| super::config().is_some_and(|c| c.watch.iter().any(|w| w.package.is_some())))
}

pub(crate) fn descriptor_feedback_enabled() -> bool {
    feedback::enabled() && watching()
}

/// Whether a program is watched for packages, and host descriptors are noted. The writer
/// thread starts with the watch: it says each program's outcomes even if it never runs.
pub(crate) fn noting() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    !gameplay::ended() && *ON.get_or_init(|| {
        let on = watching();
        if on {
            let _ = super::writer();
        }
        if on && cfg!(feature = "diagnostics") && crate::host::dred_on() {
            tracing::warn!(
                "LARP_RECORD :p with LARP_D3D12_DRED on: every draw and dispatch is noted in full, most of the frame; \
                 capture with it off"
            );
        }
        on
    })
}

fn note(at: D3D12_CPU_DESCRIPTOR_HANDLE, noted: Noted) {
    let mut notes = lock(&NOTES);
    if !gameplay::ended() {
        notes.get_or_insert_with(HashMap::new).insert(at.ptr, noted);
    }
}

pub(crate) fn forget_note(at: D3D12_CPU_DESCRIPTOR_HANDLE) {
    if let Some(notes) = lock(&NOTES).as_mut() {
        notes.remove(&at.ptr);
    }
}

fn raw(resource: Option<&ID3D12Resource>) -> usize {
    resource.map_or(0, |r| r.as_raw() as usize)
}

/// A shader resource view written at `at`.
pub(crate) fn note_srv(
    at: D3D12_CPU_DESCRIPTOR_HANDLE,
    resource: Option<&ID3D12Resource>,
    desc: Option<&D3D12_SHADER_RESOURCE_VIEW_DESC>,
    owner: Option<&Arc<HostTexture>>,
) {
    if noting() {
        note(at, Noted::Srv(raw(resource), owner.map(Arc::downgrade), desc.copied()));
    }
}

pub(crate) fn note_event_srv(
    at: D3D12_CPU_DESCRIPTOR_HANDLE,
    resource: &ID3D12Resource,
    desc: &D3D12_SHADER_RESOURCE_VIEW_DESC,
    owner: &Arc<Hosted>,
) {
    if noting() {
        note(at, Noted::EventSrv(raw(Some(resource)), Arc::downgrade(owner), *desc));
    }
}

/// An unordered access view written at `at`.
pub(crate) fn note_uav(
    at: D3D12_CPU_DESCRIPTOR_HANDLE,
    resource: Option<&ID3D12Resource>,
    desc: Option<&D3D12_UNORDERED_ACCESS_VIEW_DESC>,
    owner: Option<&Arc<HostTexture>>,
) {
    if noting() {
        note(at, Noted::Uav(raw(resource), owner.map(Arc::downgrade), desc.copied()));
    }
}

/// A constant buffer view of `buffer` (none: a null view) written at `at`.
pub(crate) fn note_cbv(at: D3D12_CPU_DESCRIPTOR_HANDLE, buffer: Option<&ID3D12Resource>, desc: &D3D12_CONSTANT_BUFFER_VIEW_DESC) {
    if !noting() {
        return;
    }
    let noted = match buffer {
        // SAFETY: a live buffer.
        Some(b) => Noted::Cbv(raw(Some(b)), desc.BufferLocation - unsafe { b.GetGPUVirtualAddress() }, desc.SizeInBytes),
        None => Noted::NullCbv,
    };
    note(at, noted);
}

pub(crate) fn note_sampler(at: D3D12_CPU_DESCRIPTOR_HANDLE, desc: &D3D12_SAMPLER_DESC) {
    if noting() {
        note(at, Noted::Sampler(*desc));
    }
}

/// The resources of the slots the view heap keeps nothing for, by descriptor: a list's own
/// slots (`HostHeap::make_held`, the list holds them until it has run) and the staged views
/// (`crate::descriptor::stage`: a kept view's `Staged`, a frame set's resources). Taken when
/// the view is made, held here too until its slot is returned, while a program is
/// watched for packages; a package holds its own until it is written.
static HELD: Mutex<Option<HashMap<usize, ID3D12Resource>>> = Mutex::new(None);

/// A slot the heap keeps nothing for, at `at`, now shows `resource` (none: nothing).
pub(crate) fn note_held(at: D3D12_CPU_DESCRIPTOR_HANDLE, resource: Option<&ID3D12Resource>) {
    if !noting() {
        return;
    }
    let mut held = lock(&HELD);
    if gameplay::ended() {
        return;
    }
    let held = held.get_or_insert_with(HashMap::new);
    match resource {
        Some(r) => held.insert(at.ptr, r.clone()),
        None => held.remove(&at.ptr),
    };
}

/// Retire the capture's extra reference before the allocator can reuse these slots.
pub(crate) fn forget_transient(slots: impl IntoIterator<Item = D3D12_CPU_DESCRIPTOR_HANDLE>) {
    if !watching() {
        return;
    }
    let mut notes = lock(&NOTES);
    let mut held = lock(&HELD);
    for at in slots {
        if let Some(notes) = notes.as_mut() {
            notes.remove(&at.ptr);
        }
        if let Some(held) = held.as_mut() {
            held.remove(&at.ptr);
        }
    }
}

// ----------------------------------------------------------------------------
// What a dispatch binds

/// A root argument as the host list has it.
#[derive(Clone)]
pub(crate) enum Root {
    Unknown,
    Constants(Vec<u32>),
    Srv(u64),
    Cbv(u64),
    Uav(u64),
    Table(u64),
}

/// What `crate::draw` knows of a dispatch or a draw at its bind.
pub(crate) struct Bound<'a> {
    pub(crate) roots: Vec<Root>,
    /// The words of the stages' table lists (`larp_shader::emit::SLOT_TABLES`).
    pub(crate) words: Vec<u32>,
    pub(crate) views: Option<&'a HostHeap>,
    pub(crate) samplers: Option<&'a HostHeap>,
    /// The buffers its root views may lie in, each with the host address of a title root
    /// view in it and the bytes that view has (0: not said).
    pub(crate) buffers: Vec<(ID3D12Resource, u64, u64)>,
    /// A draw's own.
    pub(crate) draw: Option<DrawBound>,
}

/// The bytes a constant or buffer view the shader reads in place in the title's heap
/// (`CONSTANTS_IN_HEAP`) is captured for: its end is not known here.
const IN_PLACE: u64 = 64 << 10;

enum TextureSource {
    Title(Arc<HostTexture>),
    Event(Arc<Hosted>),
}

/// A resource of the package being planned.
struct Planned {
    resource: ID3D12Resource,
    texture: Option<TextureSource>,
    uav: bool,
    /// Written by the draw as a target: copied after it, as an unordered view is.
    written: bool,
    /// A buffer's byte ranges read, and the bytes of its views' elements.
    extents: Vec<(u64, u64)>,
    elements: Vec<u64>,
    /// The byte of the buffer its package's buffer begins at ([`rebase`]).
    base: u64,
}

#[derive(Default)]
struct Plan {
    resources: Vec<Planned>,
    views: Vec<HeapView>,
}

impl Plan {
    fn index(&mut self, resource: &ID3D12Resource) -> u32 {
        if let Some(i) = self.resources.iter().position(|r| r.resource.as_raw() == resource.as_raw()) {
            return i as u32;
        }
        self.resources.push(Planned {
            resource: resource.clone(),
            texture: None,
            uav: false,
            written: false,
            extents: Vec::new(),
            elements: Vec::new(),
            base: 0,
        });
        (self.resources.len() - 1) as u32
    }

    fn read(&mut self, index: u32, start: u64, len: u64, element: u64, writes: bool) {
        let r = &mut self.resources[index as usize];
        r.extents.push((start, len));
        r.elements.push(element);
        r.uav |= writes;
    }
}

type Refused = String;

fn buffer_width(resource: &ID3D12Resource) -> Option<u64> {
    // SAFETY: a live resource.
    let d = unsafe { resource.GetDesc() };
    (d.Dimension == D3D12_RESOURCE_DIMENSION_BUFFER).then_some(d.Width)
}

/// The live resources slot `slot` of `heap` may show: what the heap keeps there, what a list
/// holds there (its own slots, [`note_held`]), and the host copy of the title texture its
/// note names.
fn showable(heap: &HostHeap, slot: u32, noted: &Noted) -> Vec<ID3D12Resource> {
    let mut all: Vec<ID3D12Resource> = heap.kept_at(slot).into_iter().collect();
    all.extend(lock(&HELD).as_ref().and_then(|h| h.get(&heap.cpu(slot).ptr)).cloned());
    if let Noted::Srv(_, Some(owner), _) | Noted::Uav(_, Some(owner), _) = noted
    {
        all.extend(owner.upgrade().map(|t| t.texture.clone()));
    }
    all
}

/// The view a noted descriptor makes, its resource entered in `plan`: the resource the note
/// names, found live among `showable` (else the descriptor was written by a path that notes
/// nothing, or shows a resource let go since).
fn view_of(
    plan: &mut Plan,
    slot: u32,
    noted: Noted,
    showable: Vec<ID3D12Resource>,
    heap_view: u32,
    finished: u64,
) -> Result<View, Refused> {
    let resource = match &noted {
        Noted::Srv(r, ..) | Noted::EventSrv(r, ..) | Noted::Uav(r, ..) | Noted::Cbv(r, ..) => *r,
        Noted::NullCbv | Noted::Sampler(_) => 0,
    };
    let held = match resource {
        0 => None,
        r => Some(showable.into_iter().find(|k| k.as_raw() as usize == r).ok_or_else(|| {
            format!(
                "slot {slot}: the resource its last noted write named is held neither by the heap, nor by a list, nor as \
                 its title texture's host copy"
            )
        })?),
    };
    let Some(held) = held else {
        return match noted {
            Noted::Srv(_, _, Some(d)) => viper_capture::d3d12::srv_view(None, &d),
            Noted::Uav(_, _, Some(d)) => viper_capture::d3d12::uav_view(None, &d),
            Noted::NullCbv => Some(View::NullCbv),
            _ => None,
        }
        .ok_or_else(|| format!("slot {slot}: a null view of no description"));
    };
    let index = plan.index(&held);
    let view = match &noted {
        Noted::Cbv(_, offset, bytes) => Some(View::Cbv { resource: index, offset: *offset, bytes: *bytes }),
        Noted::Srv(_, _, Some(d)) | Noted::EventSrv(_, _, d) => viper_capture::d3d12::srv_view(Some(index), d),
        Noted::Uav(_, _, Some(d)) => viper_capture::d3d12::uav_view(Some(index), d),
        Noted::Srv(..) | Noted::Uav(..) => whole_view(&held, index, matches!(noted, Noted::Uav(..))),
        _ => None,
    }
    .ok_or_else(|| format!("slot {slot}: a view the package cannot describe"))?;
    if let Some((element, start, len)) = view.buffer_bytes() {
        // The heap's view of the title's heap is read where the lists say, not whole.
        if slot != heap_view {
            plan.read(index, start, len, element, view.writes());
        }
    } else if buffer_width(&held).is_some() {
        return Err(format!("slot {slot}: a buffer view of a format of no plain size"));
    }
    let resource = &mut plan.resources[index as usize];
    resource.uav |= view.writes();
    if buffer_width(&held).is_none() {
        let source = match noted {
            Noted::EventSrv(_, owner, _) => {
                TextureSource::Event(event_source(&held, &owner, finished).map_err(|why| format!("slot {slot}: {why}"))?)
            }
            Noted::Srv(_, owner, _) | Noted::Uav(_, owner, _) => {
                let texture = owner.and_then(|owner| owner.upgrade())
                    .filter(|t| t.texture.as_raw() == held.as_raw())
                    .ok_or_else(|| format!("slot {slot}: its exact title texture owner is unavailable"))?;
                TextureSource::Title(texture)
            }
            _ => return Ok(view),
        };
        if resource.texture.as_ref().is_some_and(|prior| std::mem::discriminant(prior) != std::mem::discriminant(&source)) {
            return Err(format!("slot {slot}: conflicting sources for the same texture"));
        }
        resource.texture = Some(source);
    }
    Ok(view)
}

fn event_source(resource: &ID3D12Resource, owner: &Weak<Hosted>, finished: u64) -> Result<Arc<Hosted>, Refused> {
    let owner = owner.upgrade().ok_or("its registry texture was retired")?;
    if !owner.made().is_some_and(|r| r.as_raw() == resource.as_raw()) {
        return Err("its registry texture no longer matches the descriptor".into());
    }
    if !owner.capture_source() {
        return Err(format!("its {} has no supported capture copy state", owner.capture_name()));
    }
    if !owner.capture_ready(finished) {
        return Err(format!("its {} has no completed full upload", owner.capture_name()));
    }
    Ok(owner)
}

/// The default view of a whole texture (a view written with no description).
fn whole_view(resource: &ID3D12Resource, index: u32, uav: bool) -> Option<View> {
    // SAFETY: a live resource.
    let d = unsafe { resource.GetDesc() };
    let layers = u32::from(d.DepthOrArraySize);
    let dimension = match (d.Dimension, layers > 1) {
        (D3D12_RESOURCE_DIMENSION_TEXTURE1D, false) => ViewDimension::One,
        (D3D12_RESOURCE_DIMENSION_TEXTURE1D, true) => ViewDimension::OneArray,
        (D3D12_RESOURCE_DIMENSION_TEXTURE2D, false) => ViewDimension::Two,
        (D3D12_RESOURCE_DIMENSION_TEXTURE2D, true) => ViewDimension::TwoArray,
        (D3D12_RESOURCE_DIMENSION_TEXTURE3D, _) => ViewDimension::Three,
        _ => return None,
    };
    let slices = if dimension == ViewDimension::Three { [0, if uav { layers } else { 1 }] } else { [0, layers] };
    let format = d.Format.0 as u32;
    Some(if uav {
        View::UavTexture { resource: index, format, dimension, mip: 0, slices, plane: 0 }
    } else {
        View::SrvTexture {
            resource: index,
            format,
            dimension,
            mapping: 0,
            mips: [0, u32::from(d.MipLevels)],
            slices,
            plane: 0,
            min_lod: 0.0,
        }
    })
}

/// Why the program's translation cannot be packaged, if it cannot.
fn unpackaged(p: &HostPipeline) -> Option<&'static str> {
    if p.mesh {
        return Some("a mesh pipeline");
    }
    if p.quad_stage || p.stages.iter().any(|s| s.quad) {
        return Some("a quad mask variant of its pipeline");
    }
    p.stages.iter().find_map(unpackaged_stage)
}

/// Why a stage's translation cannot be packaged, if it cannot.
fn unpackaged_stage(stage: &Stage) -> Option<&'static str> {
    let host = &stage.translated().host;
    if stage.plan.memory || stage.plan.structures {
        return Some("it reads title memory by address or traces structures");
    }
    if host.root_srvs.contains(&larp_shader::emit::SLOT_STRIDES) {
        return Some("it reads the title heap's buffer metadata");
    }
    if stage.heap_structures || stage.walks_listed {
        return Some("it reads ray-tracing structures");
    }
    None
}

/// The heap slot a table's shader-visible handle names.
fn slot_of(heap: &HostHeap, handle: u64) -> Option<u32> {
    let (first, step) = (heap.gpu_handle(0).ptr, heap.gpu_handle(1).ptr - heap.gpu_handle(0).ptr);
    let offset = handle.checked_sub(first)?;
    if step == 0 || !offset.is_multiple_of(step) {
        return None;
    }
    let slot = u32::try_from(offset / step).ok()?;
    (slot < heap_size(heap)).then_some(slot)
}

fn heap_size(heap: &HostHeap) -> u32 {
    // SAFETY: a live heap.
    unsafe { heap.heap.GetDesc() }.NumDescriptors
}

/// The arguments of `layout`'s parameters, their resources entered in `plan`; and the
/// slots of the tables they name.
fn arguments(plan: &mut Plan, layout: &[Parameter], b: &Bound) -> Result<(Vec<Argument>, Vec<u32>), Refused> {
    let mut all = Vec::new();
    let mut slots = Vec::new();
    for (i, p) in layout.iter().enumerate() {
        let argument = argument(plan, b, p, i)?;
        if let Argument::Table(slot) = argument {
            slots.push(slot);
        }
        all.push(argument);
    }
    Ok((all, slots))
}

fn argument(plan: &mut Plan, b: &Bound, parameter: &Parameter, index: usize) -> Result<Argument, Refused> {
    let root = b.roots.get(index).ok_or_else(|| format!("root {index}: missing argument"))?;
    match (parameter, root) {
        (Parameter::Constants { count, .. }, Root::Constants(words)) if words.len() == *count as usize => {
            Ok(Argument::Constants(words.clone()))
        }
        (Parameter::Table { .. }, Root::Table(handle)) => b.views
            .and_then(|heap| slot_of(heap, *handle))
            .map(Argument::Table)
            .ok_or_else(|| format!("root {index}: a table outside the bound view heap")),
        (Parameter::Srv { .. }, Root::Srv(va))
        | (Parameter::Cbv { .. }, Root::Cbv(va))
        | (Parameter::Uav { .. }, Root::Uav(va)) => {
            root_view(plan, b, *va, matches!(root, Root::Uav(_))).ok_or_else(|| format!("root {index}: a view in no known buffer"))
        }
        _ => Err(format!("root {index}: an argument the list does not say")),
    }
}

/// A root view at host address `va`: in which buffer, and the bytes from there it reads
/// (those of the title's view it was made from, which may begin up to 15 bytes after it,
/// else the rest of the buffer).
fn root_view(plan: &mut Plan, b: &Bound, va: u64, writes: bool) -> Option<Argument> {
    if va == 0 {
        return Some(Argument::View { resource: None, offset: 0 });
    }
    let inside = |r: &ID3D12Resource| {
        // SAFETY: a live buffer.
        let base = unsafe { r.GetGPUVirtualAddress() };
        buffer_width(r).is_some_and(|w| va >= base && va < base + w)
    };
    let (buffer, _, _) = b.buffers.iter().find(|(r, ..)| inside(r))?;
    let said = b.buffers.iter().find(|(r, at, size)| inside(r) && *size != 0 && (va..va + 16).contains(at));
    // SAFETY: a live buffer.
    let offset = va - unsafe { buffer.GetGPUVirtualAddress() };
    let rest = buffer_width(buffer)? - offset;
    let len = said.map_or(rest, |(_, at, size)| (at - va + size).min(rest));
    let index = plan.index(buffer);
    plan.read(index, offset, len, 4, writes);
    Some(Argument::View { resource: Some(index), offset })
}

/// The slots `words` name, and the bytes of the heap view they read in place.
fn listed(words: &[u32], heap_view: u32) -> (Vec<u32>, Vec<(u64, u64)>) {
    let flag = larp_shader::emit::CONSTANTS_IN_HEAP;
    let (mut slots, mut in_place) = (Vec::new(), Vec::new());
    for &w in words {
        if w & flag == 0 {
            slots.push(w);
        } else {
            slots.push(heap_view);
            in_place.push((u64::from(w & 0x0fff_ffff) * 16, IN_PLACE));
        }
    }
    slots.sort_unstable();
    slots.dedup();
    (slots, in_place)
}

/// The package of a dispatch of `p` bound as `b`, planned: the manifest with no blob,
/// and its resources. `Err`: why it cannot be packaged.
fn plan(
    device: &ID3D12Device,
    p: &HostPipeline,
    tested: &Stage,
    b: &Bound,
    dispatch: Option<[u32; 3]>,
    feedback: Option<&[u32]>,
) -> Result<(Manifest, Vec<Planned>, Vec<(u32, descriptor_stamps::Stamp)>), Refused> {
    if let Some(why) = unpackaged(p) {
        return Err(why.to_owned());
    }
    let mut slots = Vec::new();
    for stage in &p.stages {
        if let Some(why) = dependencies::unresolved(stage, b, &mut slots)?
            && feedback.is_none()
        {
            return Err(why);
        }
    }
    let root = viper_capture::d3d12::root_layout(&p.root_blob)?;
    let views_heap = b.views.ok_or("no view heap bound")?;
    let heap_view = larp_shader::emit::heap_view_slot();
    let mut plan = Plan::default();
    let draw = b.draw.as_ref().map(|d| draws::draw(&mut plan, p, tested, d)).transpose()?;
    let (arguments, tables) = arguments(&mut plan, &root.parameters, b)?;
    let (listed, in_place) = listed(&b.words, heap_view);
    slots.extend(tables);
    slots.extend(listed);
    slots.extend(feedback.iter().flat_map(|slots| slots.iter().copied()));
    slots.sort_unstable();
    slots.dedup();
    let stamps = if feedback.is_some() {
        slots.iter().copied().filter(|&slot| !views_heap.held_by_lists(slot))
            .map(|slot| views_heap.capture_stamp(slot).map(|stamp| (slot, stamp))
                .ok_or_else(|| format!("slot {slot}: its title descriptor is not stable")))
            .collect::<Result<Vec<_>, _>>()?
    } else {
        Vec::new()
    };
    let finished = crate::host::finished();
    for (slot, note) in notes(views_heap, slots.iter().copied()) {
        let view = resolve_slot(&mut plan, views_heap, slot, note, heap_view, finished, feedback.is_some())?;
        if slot == heap_view {
            read_in_place(&mut plan, &view, &in_place)?;
        }
        plan.views.push(HeapView { slot, view });
    }
    let samplers = b.samplers.map_or(SamplerHeap { size: 0, samplers: Vec::new() }, |h| {
        let size = heap_size(h);
        let samplers = notes(h, 0..size)
            .into_iter()
            .filter_map(|(slot, note)| match note {
                Some(Noted::Sampler(d)) => Some(HeapSampler { slot, sampler: viper_capture::d3d12::sampler(&d) }),
                _ => None,
            })
            .collect();
        SamplerHeap { size, samplers }
    });
    let translated = tested.translated();
    let options = crate::program_options::of(tested.shader.container())
        .cloned()
        .unwrap_or_else(larp_shader::emit::Options::from_env);
    let mut manifest = Manifest {
        schema: if draw.is_some() { DRAW_SCHEMA } else { SCHEMA }.to_owned(),
        program: Program { hash: tested.shader.hash.clone(), stage: tested.shader.stage.to_owned() },
        translation: Translation {
            settings: viper_capture::shader::settings(&options),
            settings_digest: options.digest(),
            translator: viper_capture::shader::sources().to_owned(),
            diagnostics: cfg!(feature = "diagnostics"),
            interface: Some(viper_capture::shader::interface(&translated.host)),
            dxil: String::new(),
            console: None,
        },
        root,
        resources: Vec::new(),
        heap: ViewHeap { size: heap_size(views_heap), views: plan.views },
        samplers,
        arguments,
        dispatch,
        draw,
        outputs: Vec::new(),
        capture: Default::default(),
    };
    rebase(device, &mut manifest, &mut plan.resources)?;
    if let Some((slot, _)) = stamps.iter().find(|(_, stamp)| !stamp.still_current()) {
        return Err(format!("slot {slot}: its title descriptor changed while planning copies"));
    }
    Ok((manifest, plan.resources, stamps))
}

fn read_in_place(plan: &mut Plan, view: &View, ranges: &[(u64, u64)]) -> Result<(), Refused> {
    let Some(index) = view.resource() else { return Ok(()) };
    if ranges.is_empty() {
        return Ok(());
    }
    let (_, first, whole) = view.buffer_bytes().ok_or("the heap view is no buffer view")?;
    for &(start, len) in ranges {
        let at = first.checked_add(start).ok_or("an in-place heap view with an overflowing offset")?;
        let bytes = len.min(whole.checked_sub(start).ok_or("an in-place range beyond the heap view")?);
        plan.read(index, at, bytes, 16, false);
    }
    Ok(())
}

fn notes(heap: &HostHeap, slots: impl Iterator<Item = u32>) -> Vec<(u32, Option<Noted>)> {
    let count = heap_size(heap);
    let notes = lock(&NOTES);
    slots.map(|slot| {
        let note = notes.as_ref().filter(|_| slot < count).and_then(|n| n.get(&heap.cpu(slot).ptr).cloned());
        (slot, note)
    }).collect()
}

fn resolve_slot(
    plan: &mut Plan,
    heap: &HostHeap,
    slot: u32,
    note: Option<Noted>,
    heap_view: u32,
    finished: u64,
    verified_title_slots: bool,
) -> Result<View, Refused> {
    if slot >= heap_size(heap) {
        return Err(format!("slot {slot}: outside the bound view heap"));
    }
    match note {
        Some(Noted::EventSrv(..) | Noted::Srv(_, Some(_), _) | Noted::Uav(_, Some(_), _))
            if !heap.held_by_lists(slot) && !verified_title_slots =>
        {
            Err(format!("slot {slot}: a texture in a mutable title slot"))
        }
        Some(noted) => {
            let live = showable(heap, slot, &noted);
            view_of(plan, slot, noted, live, heap_view, finished)
        }
        None if slot == heap.title_null() => Ok(View::NullSrv { dimension: ViewDimension::Buffer, format: 0, raw: true }),
        None => Err(format!("slot {slot}: made where the recorder notes nothing")),
    }
}

/// Each buffer's ranges captured from the last 64 KiB boundary before its first that keeps
/// its views whole (from its start if a view begins before that), its views and root
/// views moved back by it; and its resource entries.
fn rebase(device: &ID3D12Device, m: &mut Manifest, planned: &mut [Planned]) -> Result<(), Refused> {
    for (i, r) in planned.iter_mut().enumerate() {
        let i = i as u32;
        if r.texture.is_some() {
            m.resources.push(texture_entry(device, r)?);
            continue;
        }
        let ranges = viper_capture::merge(r.extents.clone());
        let first = ranges.first().map_or(0, |e| e.0);
        let views: Vec<&mut HeapView> = m.heap.views.iter_mut().filter(|v| v.view.resource() == Some(i)).collect();
        let candidate = viper_capture::capture_base(first, &r.elements);
        let base = if views.iter().all(|v| v.view.rebased(candidate).is_some()) { candidate } else { 0 };
        let viewed = views.iter().filter_map(|v| v.view.buffer_bytes()).map(|(_, start, len)| start + len).max();
        for v in views {
            v.view = v.view.rebased(base).ok_or_else(|| format!("slot {}: its view moved by {base:#x}", v.slot))?;
        }
        r.base = base;
        let end = ranges.last().map_or(0, |e| e.0 + e.1).max(viewed.unwrap_or(0));
        let spans = ranges.iter().map(|&(offset, bytes)| Span { offset: offset - base, bytes, blob: None }).collect();
        m.resources.push(Resource::Buffer { bytes: (end - base).max(1), uav: r.uav, ranges: spans });
        for a in &mut m.arguments {
            if let Argument::View { resource: Some(r), offset } = a
                && *r == i
            {
                *offset -= base;
            }
        }
        if let Some(d) = &mut m.draw {
            d.vertex_buffers.iter_mut().filter(|v| v.resource == i).for_each(|v| v.offset -= base);
            d.index_buffer.iter_mut().filter(|v| v.resource == i).for_each(|v| v.offset -= base);
        }
    }
    Ok(())
}

fn texture_entry(device: &ID3D12Device, r: &Planned) -> Result<Resource, Refused> {
    // SAFETY: a live resource.
    let d = unsafe { r.resource.GetDesc() };
    let planes = viper_capture::d3d12::planes(device, d.Format);
    if matches!(r.texture, Some(TextureSource::Event(_))) && planes != 1 {
        return Err("a registry texture has more than one plane".into());
    }
    let mut entry = viper_capture::d3d12::texture(&d, r.uav, planes).ok_or("a multisampled texture")?;
    let (layouts, _) = footprints(device, &d, 0)?;
    if let Resource::Texture { subresources, .. } = &mut entry {
        *subresources = layouts
            .iter()
            .map(|(f, rows, row_bytes)| Subresource {
                row_bytes: *row_bytes as u32,
                rows: *rows,
                slices: f.Footprint.Depth,
                blob: None,
            })
            .collect();
    }
    Ok(entry)
}

/// Every subresource's placed footprint from `base` (each plane's), its rows and row bytes,
/// and the bytes all take.
fn footprints(device: &ID3D12Device, d: &D3D12_RESOURCE_DESC, base: u64) -> Result<(Vec<(D3D12_PLACED_SUBRESOURCE_FOOTPRINT, u32, u64)>, u64), Refused> {
    let layers = if d.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D { 1 } else { u32::from(d.DepthOrArraySize) };
    let n = (u32::from(d.MipLevels) * layers * viper_capture::d3d12::planes(device, d.Format)) as usize;
    let (mut layouts, mut rows, mut row_bytes, mut total) = (vec![Default::default(); n], vec![0u32; n], vec![0u64; n], 0u64);
    // SAFETY: outputs for `n` subresources of a texture's description.
    unsafe {
        device.GetCopyableFootprints(
            d,
            0,
            n as u32,
            base,
            Some(layouts.as_mut_ptr()),
            Some(rows.as_mut_ptr()),
            Some(row_bytes.as_mut_ptr()),
            Some(&mut total),
        )
    };
    if total == u64::MAX {
        return Err("a texture of planes or of no footprint".to_owned());
    }
    Ok((layouts.into_iter().zip(rows).zip(row_bytes).map(|((l, r), b)| (l, r, b)).collect(), total))
}

// ----------------------------------------------------------------------------
// The copies

/// A package whose copies are recorded, waiting for its list to run.
struct Pending {
    id: u64,
    list: u64,
    ordinal: Option<u64>,
    frame: u64,
    readback: ID3D12Resource,
    manifest: Manifest,
    copied: Vec<Copied>,
    /// Per resource: whether it is copied after the dispatch, and where.
    after: Vec<Option<Copied>>,
    planned: Arc<Vec<Planned>>,
    deferred_depth: Vec<usize>,
    dxil: Vec<u8>,
    console: Vec<u8>,
    /// A draw's other stage: its DXIL and console program.
    partner: Option<(Vec<u8>, Vec<u8>)>,
    /// An indirect dispatch's: where its record's groups lie in the read-back.
    indirect: Option<u64>,
    gameplay: Option<gameplay::Attempt>,
    feedback: Option<feedback::Proof>,
}

static PENDING: Mutex<Vec<Pending>> = Mutex::new(Vec::new());
static NEXT: AtomicU64 = AtomicU64::new(1);

/// What [`after`] copies of a packaged dispatch.
pub(crate) struct Token {
    id: Option<u64>,
    feedback: Option<feedback::Binding>,
}

/// Where each resource's copies go from `at` on, before and after the dispatch: the
/// read-back's places and its size.
fn layout(device: &ID3D12Device, planned: &[Planned], m: &Manifest) -> Result<(Vec<Copied>, Vec<Option<Copied>>, u64), Refused> {
    let mut at = 0u64;
    let mut place = |r: &Resource| -> Result<Copied, Refused> {
        Ok(match r {
            Resource::Buffer { ranges, .. } => Copied::Buffer {
                before: ranges
                    .iter()
                    .map(|s| {
                        let here = at;
                        at = (at + s.bytes).next_multiple_of(ALIGN);
                        here
                    })
                    .collect(),
                after: None,
            },
            Resource::Texture { .. } => {
                let d = viper_capture::d3d12::texture_desc(r).ok_or("a texture too large")?;
                let (layouts, total) = footprints(device, &d, at)?;
                at = (at + total).next_multiple_of(ALIGN);
                Copied::Texture {
                    before: layouts
                        .iter()
                        .map(|(f, rows, _)| Rows {
                            at: f.Offset,
                            pitch: u64::from(f.Footprint.RowPitch),
                            rows: *rows,
                            slices: f.Footprint.Depth,
                        })
                        .collect(),
                    after: None,
                }
            }
        })
    };
    let before = m.resources.iter().map(&mut place).collect::<Result<Vec<_>, _>>()?;
    let after = m
        .resources
        .iter()
        .zip(planned)
        .map(|(r, p)| (p.uav || p.written).then(|| place(r)).transpose())
        .collect::<Result<Vec<_>, _>>()?;
    Ok((before, after, at))
}

/// Validates the copies before recording any commands into the list.
fn record_copies(
    device: &ID3D12Device,
    list: &HostList,
    planned: &[Planned],
    m: &Manifest,
    copied: &[Option<&Copied>],
    targets: (&ID3D12Resource, Option<(&ID3D12Resource, u64, u64)>),
) -> Result<(), Refused> {
    record_copies_on(device, list, planned, m, copied, targets, single_graphics_queue())
}

fn single_graphics_queue() -> bool {
    !crate::host::late() || crate::queues::for_kind(2) == crate::queues::GRAPHICS
}

fn record_copies_on(
    device: &ID3D12Device,
    list: &HostList,
    planned: &[Planned],
    m: &Manifest,
    copied: &[Option<&Copied>],
    (readback, record): (&ID3D12Resource, Option<(&ID3D12Resource, u64, u64)>),
    single_queue: bool,
) -> Result<(), Refused> {
    let bytes = buffer_width(readback).ok_or("a read-back resource that is not a buffer")?;
    let textures = prepare_copies(device, list, planned, m, copied, (bytes, record), single_queue)?;
    record_prepared_copies(list, planned, m, copied, (readback, record), textures);
    Ok(())
}

fn prepare_copies(
    device: &ID3D12Device,
    list: &HostList,
    planned: &[Planned],
    m: &Manifest,
    copied: &[Option<&Copied>],
    (bytes, record): (u64, Option<(&ID3D12Resource, u64, u64)>),
    single_queue: bool,
) -> Result<Vec<Option<TextureCopy>>, Refused> {
    if planned.len() != m.resources.len() || m.resources.len() != copied.len() {
        return Err("resources and copy locations do not match".into());
    }
    if let Some((from, offset, at)) = record
        && (!buffer_width(from).is_some_and(|width| copy_fits(offset, RECORD, width))
            || !copy_fits(at, RECORD, bytes))
    {
        return Err("an indirect record outside a copy buffer".into());
    }
    planned
        .iter()
        .zip(&m.resources)
        .zip(copied)
        .map(|((p, resource), copy)| match (resource, copy) {
            (_, None) => Ok(None),
            (Resource::Buffer { ranges, .. }, Some(Copied::Buffer { before, .. })) => {
                let width = buffer_width(&p.resource).ok_or("a buffer capture of a non-buffer resource")?;
                if ranges.len() != before.len()
                    || !ranges.iter().zip(before).all(|(span, &at)| {
                        p.base.checked_add(span.offset).is_some_and(|from| copy_fits(from, span.bytes, width))
                            && copy_fits(at, span.bytes, bytes)
                    })
                {
                    return Err("a recorded buffer range outside a copy buffer".into());
                }
                Ok(None)
            }
            (Resource::Texture { .. }, Some(Copied::Texture { before, .. })) => {
                prepare_texture(device, list, p, before, bytes, single_queue).map(Some)
            }
            _ => Err("a resource and its copy have different dimensions".into()),
        })
        .collect()
}

fn record_prepared_copies(
    list: &HostList,
    planned: &[Planned],
    m: &Manifest,
    copied: &[Option<&Copied>],
    (readback, record): (&ID3D12Resource, Option<(&ID3D12Resource, u64, u64)>),
    textures: Vec<Option<TextureCopy>>,
) {
    crate::barriers::wait(list, crate::barriers::Wait::Dump);
    let l = &list.list;
    for (((p, r), c), prepared) in planned.iter().zip(&m.resources).zip(copied).zip(textures) {
        match (r, c) {
            (Resource::Buffer { ranges, .. }, Some(Copied::Buffer { before, .. })) => {
                for (s, &at) in ranges.iter().zip(before) {
                    // SAFETY: an open list; live buffers; each range inside both.
                    unsafe { l.CopyBufferRegion(readback, at, &p.resource, p.base + s.offset, s.bytes) };
                }
            }
            (Resource::Texture { .. }, Some(Copied::Texture { .. })) => {
                let prepared = prepared.expect("a prepared texture copy");
                match &p.texture {
                    Some(TextureSource::Title(texture)) if !prepared.barriers[0].is_empty() || prepared.legacy.is_some() => {
                        list.note_capture_bracket(texture);
                    }
                    Some(TextureSource::Event(owner)) if owner.capture_loaded() => {
                        list.note_capture_mip_readback(&p.resource);
                    }
                    _ => {}
                }
                record_texture_copy(l, &p.resource, readback, &prepared);
            }
            _ => {}
        }
    }
    if let Some((from, offset, at)) = record {
        // SAFETY: an open list; live buffers; the record and its place inside both.
        unsafe { l.CopyBufferRegion(readback, at, from, offset, RECORD) };
    }
    // The copies' reads done before the dispatch may write the bytes.
    crate::barriers::wait(list, crate::barriers::Wait::CopyAfter);
}

fn record_texture_copy(
    list: &ID3D12GraphicsCommandList,
    source: &ID3D12Resource,
    readback: &ID3D12Resource,
    prepared: &TextureCopy,
) {
    crate::barriers::record_textures(list, &prepared.barriers[0]);
    if let Some(rest) = prepared.legacy {
        let barrier = crate::host::transition(source, rest, D3D12_RESOURCE_STATE_COPY_SOURCE);
        // SAFETY: preflight verified this owned resource is in its resting state.
        unsafe { list.ResourceBarrier(&[barrier]) };
    }
    copy_texture_subresources(list, source, readback, &prepared.footprints);
    if let Some(rest) = prepared.legacy {
        let barrier = crate::host::transition(source, D3D12_RESOURCE_STATE_COPY_SOURCE, rest);
        // SAFETY: returned to the state in which the caller bound the resource.
        unsafe { list.ResourceBarrier(&[barrier]) };
    }
    crate::barriers::record_textures(list, &prepared.barriers[1]);
}

fn copy_fits(offset: u64, size: u64, width: u64) -> bool {
    offset <= width && size <= width - offset
}

struct TextureCopy {
    barriers: [Vec<crate::barriers::Texture>; 2],
    legacy: Option<D3D12_RESOURCE_STATES>,
    footprints: Vec<D3D12_PLACED_SUBRESOURCE_FOOTPRINT>,
}

fn prepare_texture(
    device: &ID3D12Device,
    list: &HostList,
    planned: &Planned,
    rows: &[Rows],
    bytes: u64,
    single_queue: bool,
) -> Result<TextureCopy, Refused> {
    // SAFETY: a live texture.
    let d = unsafe { planned.resource.GetDesc() };
    let depth = d.Flags.contains(D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL);
    let mut legacy = None;
    let source = planned.texture.as_ref().ok_or("a texture of no host copy")?;
    let title_layouts = match source {
        TextureSource::Title(texture) => list.capture_layouts_declared(texture, rows.len())?,
        TextureSource::Event(_) => None,
    };
    let barriers = match source {
        TextureSource::Title(texture) if texture.rest().is_some() => {
            if !single_queue {
                return Err("a legacy title texture needs a single host graphics queue for capture".into());
            }
            if !list.capture_mip_at_rest(&planned.resource) {
                return Err("a legacy title texture is outside its resting state in this list".into());
            }
            let rest = D3D12_RESOURCE_STATES(texture.rest().unwrap() as i32);
            if !rest.contains(D3D12_RESOURCE_STATE_COPY_SOURCE) {
                legacy = Some(rest);
            }
            Default::default()
        }
        TextureSource::Title(texture) => {
            if let Some(layouts) = title_layouts.as_ref().filter(|_| depth) {
                depth_copy_barriers(&planned.resource, layouts)?
            } else if title_layouts.is_some_and(|layouts| {
                layouts.into_iter().all(|l| crate::barriers::holds(l, crate::barriers::ACCESS_COPY_SOURCE))
            }) {
                Default::default()
            } else {
                let state = list
                    .last_use(texture)
                    .ok_or("a title texture without registered use or in-list copy-source layouts")?;
                let barriers = crate::barriers::read_first(&planned.resource, state, depth);
                if barriers.is_some() && rows.len() != 1 {
                    return Err("a writable texture's full subresource layouts are not tracked for capture".into());
                }
                if state == crate::host::TEXTURE_READ && depth {
                    return Err(format!("a depth read without in-list layouts for all {} subresources", rows.len()));
                }
                if barriers.is_none() && state != crate::host::TEXTURE_READ {
                    return Err("a title texture use without a supported copy layout".into());
                }
                barriers.map_or_else(Default::default, |pair| pair.map(|barrier| vec![barrier]))
            }
        }
        TextureSource::Event(owner) => {
            if planned.uav || planned.written || !owner.capture_source() {
                return Err("a registry texture is not a read-only copy source".into());
            }
            if owner.capture_loaded() && !list.capture_mip_at_rest(&planned.resource) {
                return Err("a loaded mip handle is outside its resting state in this list".into());
            }
            Default::default()
        }
    };
    let footprints = fit_texture_footprints(device, &d, rows, bytes)?;
    Ok(TextureCopy { barriers, legacy, footprints })
}

fn fit_texture_footprints(
    device: &ID3D12Device,
    d: &D3D12_RESOURCE_DESC,
    rows: &[Rows],
    bytes: u64,
) -> Result<Vec<D3D12_PLACED_SUBRESOURCE_FOOTPRINT>, Refused> {
    let (layouts, _) = footprints(device, d, 0)?;
    if layouts.len() != rows.len() || layouts.is_empty() {
        return Err("a texture's read-back layout has the wrong subresource count".into());
    }
    let mut placed = Vec::with_capacity(rows.len());
    for ((mut layout, height, row_bytes), r) in layouts.into_iter().zip(rows) {
        let end = (u64::from(r.rows) * u64::from(r.slices))
            .checked_sub(1)
            .and_then(|last| last.checked_mul(r.pitch))
            .and_then(|last| last.checked_add(row_bytes))
            .and_then(|size| r.at.checked_add(size));
        if height != r.rows
            || layout.Footprint.Depth != r.slices
            || u64::from(layout.Footprint.RowPitch) != r.pitch
            || r.at % u64::from(D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT) != 0
            || end.is_none_or(|end| end > bytes)
        {
            return Err("a texture's read-back footprint does not match the live subresource".into());
        }
        layout.Offset = r.at;
        placed.push(layout);
    }
    Ok(placed)
}

/// Bracket each proven depth/stencil subresource in its own layout. A plane
/// already readable by copy needs no barrier, even if another plane does.
fn depth_copy_barriers(resource: &ID3D12Resource, layouts: &[u32]) -> Result<[Vec<crate::barriers::Texture>; 2], Refused> {
    use crate::barriers::{ACCESS_COPY_SOURCE, around, holds};

    let [mut before, mut after] = <[Vec<_>; 2]>::default();
    for (subresource, &layout) in layouts.iter().enumerate() {
        if holds(layout, ACCESS_COPY_SOURCE) {
            continue;
        }
        let access = match D3D12_BARRIER_LAYOUT(layout as i32) {
            D3D12_BARRIER_LAYOUT_DEPTH_STENCIL_READ => D3D12_BARRIER_ACCESS_DEPTH_STENCIL_READ,
            D3D12_BARRIER_LAYOUT_DEPTH_STENCIL_WRITE => D3D12_BARRIER_ACCESS_DEPTH_STENCIL_WRITE,
            _ => return Err(format!("a depth texture subresource in unsupported copy layout {layout}")),
        };
        let [mut read, mut restore] = around(resource, [subresource as u32, 0, 0, 0, 0, 0], layout, ACCESS_COPY_SOURCE);
        read.access[0] = access.0 as u32;
        restore.sync[1] = D3D12_BARRIER_SYNC_DEPTH_STENCIL.0 as u32;
        restore.access[1] = access.0 as u32;
        before.push(read);
        after.push(restore);
    }
    Ok([before, after])
}

fn copy_texture_subresources(
    list: &ID3D12GraphicsCommandList,
    source: &ID3D12Resource,
    readback: &ID3D12Resource,
    footprints: &[D3D12_PLACED_SUBRESOURCE_FOOTPRINT],
) {
    for (index, &placed) in footprints.iter().enumerate() {
        // SAFETY: an open list; live resources; the footprint is the subresource's own,
        // placed inside the read-back buffer.
        unsafe {
            let to = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(readback),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: placed },
            };
            let from = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(source),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: index as u32 },
            };
            list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
        }
    }
}

struct Config {
    dir: PathBuf,
    most: u32,
    cap: u64,
    gameplay: Option<Mutex<gameplay::Schedule>>,
}

fn config() -> &'static Config {
    static CONFIG: OnceLock<Config> = OnceLock::new();
    CONFIG.get_or_init(|| {
        let gameplay = super::gameplay_mode();
        let cap = super::var("LARP_RECORD_PACKAGE_MB", if gameplay { 64u64 } else { 2048 }).saturating_mul(1 << 20);
        let budget = super::var("LARP_RECORD_SESSION_MB", 256u64).max(1).saturating_mul(1 << 20);
        Config {
            dir: std::env::var_os("LARP_RECORD_PACKAGES_DIR").map_or_else(|| super::base().join("packages"), PathBuf::from),
            most: if gameplay { 1 } else { super::var("LARP_RECORD_PACKAGES", 1u32) },
            cap,
            gameplay: gameplay.then(|| Mutex::new(gameplay::Schedule::new(super::config().map_or(0, |c| c.watch.len()), budget))),
        }
    })
}

/// How a dispatch of a watched program says its groups.
pub(crate) enum Call<'a> {
    /// A direct dispatch of these groups.
    Groups([u32; 3]),
    /// An indirect dispatch of the one record at this byte of this buffer: its groups are
    /// read back at the dispatch.
    Indirect(&'a ID3D12Resource, u64),
    /// A draw, its call in its [`Bound::draw`].
    Draw,
    /// A call of this kind that is not packaged, and why.
    Unpackaged(Kind, &'static str),
}

impl Call<'_> {
    fn kind(&self) -> Kind {
        match self {
            Call::Groups(_) => Kind::Dispatch,
            Call::Indirect(..) => Kind::Indirect,
            Call::Draw => Kind::Draw,
            Call::Unpackaged(kind, _) => *kind,
        }
    }
}

/// The bytes of an indirect dispatch's record: its groups in x, y and z.
const RECORD: u64 = 12;

/// The watched prefixes of packages, as `LARP_RECORD` names them.
fn prefixes() -> Vec<&'static str> {
    super::config().map_or_else(Vec::new, |c| c.watch.iter().filter(|w| w.package.is_some()).map(|w| w.prefix.as_str()).collect())
}

/// The first stage watched for packages, with any matching audit scope.
fn tested(stages: &[Stage]) -> Option<(&Stage, PackageMode)> {
    let config = super::config()?;
    if !config.gameplay_indices.is_empty() {
        return stages.iter()
            .filter_map(|s| Some((config.gameplay_indices.get(s.shader.hash.as_str())?, s)))
            .min_by_key(|(index, _)| *index)
            .map(|(_, stage)| (stage, PackageMode::Capture));
    }
    let watch = &config.watch;
    stages.iter().find_map(|s| {
        let hash = s.shader.hash.as_bytes();
        let mut mode = None;
        for w in watch {
            if hash.get(..w.prefix.len()).is_none_or(|p| !p.eq_ignore_ascii_case(w.prefix.as_bytes())) {
                continue;
            }
            match w.package {
                Some(PackageMode::Audit) => return Some((s, PackageMode::Audit)),
                Some(PackageMode::CaptureWithAudit) => mode = w.package,
                Some(PackageMode::Capture) if mode.is_none() => mode = w.package,
                _ => {}
            }
        }
        mode.map(|mode| (s, mode))
    })
}

/// Retain serialized state only for pipelines eligible for this session.
pub(crate) fn watches(stages: &[Stage]) -> bool {
    watching() && tested(stages).is_some()
}

/// Before a dispatch or a draw of `p` called as `call` and bound as `bound` on `list`: if
/// one of its programs is watched for packages, its call counted and, while a package is
/// wanted, its plan and the copies of what it reads. `bound` is asked for only then.
pub(crate) fn before<'a>(list: &HostList, p: &HostPipeline, call: Call, bound: impl FnOnce() -> Bound<'a>) -> Option<Token> {
    let (stage, mode, gameplay) = if let Some(schedule) = &config().gameplay {
        let frame = crate::queue::presented();
        let watch = &super::config()?.gameplay_indices;
        let matching = || p.stages.iter().filter_map(|stage| Some((*watch.get(stage.shader.hash.as_str())?, stage)));
        for (_, stage) in matching() {
            outcomes::called(&stage.shader.hash, call.kind());
        }
        let mut next = 0;
        loop {
            let (index, stage) = matching().filter(|(index, _)| *index >= next).min_by_key(|(index, _)| *index)?;
            if let Some(admission) = gameplay::Attempt::begin(schedule, index, frame) {
                break (stage, PackageMode::Capture, Some(admission));
            }
            next = index + 1;
        }
    } else {
        let (stage, mode) = tested(&p.stages)?;
        outcomes::called(&stage.shader.hash, call.kind());
        (stage, mode, None)
    };
    let program = &stage.shader.hash;
    if mode == PackageMode::Audit {
        if audit::sample(program) {
            audit::inspect(p, stage, list, &call, &bound());
        }
        return None;
    }
    if !outcomes::wanted(program, config().most) {
        return None;
    }
    let groups = match call {
        Call::Groups(groups) => Some(groups),
        Call::Indirect(..) | Call::Draw => None,
        Call::Unpackaged(_, why) => {
            outcomes::refused(program, why);
            if mode == PackageMode::CaptureWithAudit && audit::sample(program) {
                audit::inspect(p, stage, list, &call, &bound());
            }
            return None;
        }
    };
    let bound = bound();
    match start(list, p, stage, (groups, &call), &bound, gameplay) {
        Ok(token) => {
            outcomes::started(program);
            Some(token)
        }
        Err(why) => {
            outcomes::refused(program, &why);
            if mode == PackageMode::CaptureWithAudit && audit::sample(program) {
                audit::inspect(p, stage, list, &call, &bound);
            }
            None
        }
    }
}

/// A dispatch of watched `p` (`indirect` or not) that did not run, and why: counted with
/// its frame's outcome.
pub(crate) fn dropped(p: &HostPipeline, indirect: bool, why: &str) {
    let Some((stage, _)) = tested(&p.stages) else {
        return;
    };
    let kind = if indirect { Kind::Indirect } else { Kind::Dispatch };
    outcomes::dropped(&stage.shader.hash, kind, why);
}

fn start(
    list: &HostList,
    p: &HostPipeline,
    tested: &Stage,
    (groups, call): (Option<[u32; 3]>, &Call),
    b: &Bound,
    mut gameplay: Option<gameplay::Attempt>,
) -> Result<Token, Refused> {
    let device = &crate::host::host().ok_or("no host")?.device;
    if let Some(why) = unpackaged(p) {
        return Err(why.to_owned());
    }
    let heap = b.views.ok_or("no view heap bound")?;
    let needs_feedback = dependencies::unresolved(tested, b, &mut Vec::new())?;
    let feedback = if let Some(why) = needs_feedback {
        if !feedback::enabled() || !p.compute || !matches!(call, Call::Groups(..) | Call::Indirect(..)) {
            return Err(why);
        }
        dependencies::check_feedback(tested)?;
        let alternate = feedback::pipeline(device, p, tested).inspect_err(|why| {
            if why == feedback::PREPARING && let Some(admission) = gameplay.as_ref() {
                admission.defer();
            }
        })?;
        let attempt = feedback::Attempt::begin(&tested.shader.hash, heap)?;
        let binding = feedback::Binding::new(device, p, alternate, b)?;
        Some((attempt, binding))
    } else {
        None
    };
    let prepared = if feedback.as_ref().is_some_and(|(attempt, _)| attempt.slots.is_none()) {
        Err("a descriptor feedback scout is required".into())
    } else {
        plan(device, p, tested, b, groups, feedback.as_ref().and_then(|(attempt, _)| attempt.slots.as_deref()))
    };
    let (manifest, planned, stamps) = match prepared {
        Ok(prepared) => prepared,
        Err(why) => {
            let Some((attempt, binding)) = feedback else { return Err(why) };
            tracing::debug!(program = tested.shader.hash, "descriptor feedback scouting: {why}");
            let proof = binding.proof(attempt, heap, Vec::new());
            feedback::scout(list, tested, proof, gameplay)?;
            binding.begin(list);
            let _ = super::writer();
            return Ok(Token { id: None, feedback: Some(binding) });
        }
    };
    let (before, after, copied) = layout(device, &planned, &manifest)?;
    if gameplay.is_some() && after.iter().all(Option::is_none) {
        return Err("a program with no replay output".into());
    }
    let (indirect, bytes) = match call {
        Call::Indirect(..) => (Some(copied), copied + RECORD),
        _ => (None, copied),
    };
    if bytes > config().cap {
        return Err(format!("{} MiB to copy, past LARP_RECORD_PACKAGE_MB", bytes >> 20));
    }
    let bytes = bytes.max(ALIGN);
    let partner_stage = manifest.draw.as_ref().and_then(|_| p.stages.iter().find(|s| !std::ptr::eq(*s, tested)));
    if let Some(admission) = gameplay.as_mut() {
        let program_bytes = |s: &Stage| (s.translated().host.dxil.len() as u64).saturating_add(s.shader.container().len() as u64);
        let bytes = bytes.saturating_add(program_bytes(tested)).saturating_add(partner_stage.map_or(0, program_bytes))
            .saturating_add(feedback.as_ref().map_or(0, |_| feedback::transient_bytes()));
        if !gameplay::room_in_memory(bytes) || !gameplay::room_on_disk(&config().dir, bytes) {
            admission.defer();
            if let Some((attempt, _)) = &feedback {
                attempt.defer();
            }
            return Err("capture deferred for host memory or disk headroom".into());
        }
        if !admission.reserve(bytes) {
            return Err("its read-back and shader blobs would exceed LARP_RECORD_SESSION_MB".into());
        }
    }
    let deferred_depth = prelude::recording_candidates(list, &planned, &before, call)?;
    let copies: Vec<Option<&Copied>> = before
        .iter()
        .enumerate()
        .map(|(i, copied)| (!deferred_depth.contains(&i)).then_some(copied))
        .collect();
    // The record is copied right before the execution that reads it, after every write
    // before it (the copies' wait): what it holds is what the execution reads.
    let record = match (call, indirect) {
        (Call::Indirect(from, offset), Some(at)) => Some((*from, *offset, at)),
        _ => None,
    };
    let textures = prepare_copies(device, list, &planned, &manifest, &copies, (bytes, record), single_graphics_queue())?;
    let readback = super::buffer(D3D12_HEAP_TYPE_READBACK, bytes, D3D12_RESOURCE_STATE_COPY_DEST).ok_or("no read-back buffer")?;
    record_prepared_copies(list, &planned, &manifest, &copies, (&readback, record), textures);
    if let Some(admission) = gameplay.as_mut() {
        admission.recorded();
    }
    // The writer may give up before this list runs, or decline its outputs.
    let planned = Arc::new(planned);
    list.hold(Box::new((readback.clone(), Arc::clone(&planned))));
    let partner = partner_stage.map(|s| (s.translated().host.dxil.clone(), s.shader.container().to_vec()));
    let id = NEXT.fetch_add(1, Relaxed);
    let after = after.into_iter().collect();
    let (feedback, binding) = feedback.map_or((None, None), |(attempt, binding)| {
        let proof = binding.proof(attempt, heap, stamps);
        binding.begin(list);
        (Some(proof), Some(binding))
    });
    lock(&PENDING).push(Pending {
        id,
        list: list.id(),
        ordinal: None,
        frame: crate::queue::presented(),
        readback,
        dxil: tested.translated().host.dxil.clone(),
        console: tested.shader.container().to_vec(),
        partner,
        manifest,
        copied: before,
        after,
        planned,
        deferred_depth,
        indirect,
        gameplay,
        feedback,
    });
    let _ = super::writer();
    Ok(Token { id: Some(id), feedback: binding })
}

/// After the dispatch [`before`] gave `token` for: copies of what it may have written.
pub(crate) fn after(list: &HostList, token: Option<Token>) {
    let Some(token) = token else { return };
    if let Some(binding) = token.feedback {
        binding.after(list);
    }
    let Some(id) = token.id else { return };
    let mut pending = lock(&PENDING);
    let Some(p) = pending.iter_mut().find(|p| p.id == id) else { return };
    let copies: Vec<Option<&Copied>> = p.after.iter().map(Option::as_ref).collect();
    let device = crate::host::host().map(|h| &h.device).ok_or_else(|| "no host".to_owned());
    if let Err(why) = device.and_then(|device| record_copies(device, list, &p.planned, &p.manifest, &copies, (&p.readback, None))) {
        tracing::warn!(program = p.manifest.program.hash, "dispatch package: not written, its outputs not copied: {why}");
        lost(&p.manifest.program.hash, "its outputs not copied", p.gameplay.is_some());
        pending.retain(|q| q.id != id);
        return;
    }
    mark_outputs(&mut p.copied, &p.after);
}

fn mark_outputs(copied: &mut [Copied], after: &[Option<Copied>]) {
    for (c, a) in copied.iter_mut().zip(after) {
        match (c, a) {
            (Copied::Buffer { after, .. }, Some(Copied::Buffer { before, .. })) => *after = Some(before.clone()),
            (Copied::Texture { after, .. }, Some(Copied::Texture { before, .. })) => *after = Some(before.clone()),
            _ => {}
        }
    }
}

/// At the submission of `list`: its packages' submission.
pub(crate) fn submitted(list: &HostList, ordinal: u64) {
    if feedback::enabled() {
        feedback::submitted(list.id(), ordinal);
    }
    for p in lock(&PENDING).iter_mut().filter(|p| p.list == list.id() && p.ordinal.is_none()) {
        p.ordinal = Some(ordinal);
    }
}

/// On the writer thread: the packages whose lists have run, written; those whose lists
/// were never submitted, given up.
pub(crate) fn write_ready() {
    let finished = crate::host::finished();
    let now = crate::queue::presented();
    if feedback::enabled() {
        feedback::write_ready(finished, now);
    }
    let ready: Vec<Pending> = {
        let mut pending = lock(&PENDING);
        let (ready, kept) = std::mem::take(&mut *pending)
            .into_iter()
            .partition(|p| p.ordinal.map_or(now > p.frame + GIVE_UP, |o| o <= finished));
        *pending = kept;
        ready
    };
    for p in ready {
        if p.ordinal.is_none_or(|o| o > finished) {
            lost(&p.manifest.program.hash, "its list never ran", p.gameplay.is_some());
            tracing::warn!(program = p.manifest.program.hash, "dispatch package: its list never ran, not written");
            continue;
        }
        if !p.deferred_depth.is_empty() {
            outcomes::retry(&p.manifest.program.hash, "its prelude never recorded the depth copies");
            continue;
        }
        write(p);
    }
    outcomes::report(&prefixes());
    if feedback::enabled() && !gameplay::ended() {
        feedback::build_queued();
    }
    static RETIRED: AtomicBool = AtomicBool::new(false);
    if gameplay::ended() && !RETIRED.swap(true, Relaxed) {
        let held = lock(&HELD).take();
        let notes = lock(&NOTES).take();
        drop((held, notes));
    }
}

fn lost(program: &str, why: &str, gameplay: bool) {
    if gameplay {
        outcomes::retry(program, why);
    } else {
        outcomes::written(program, Err(why));
    }
}

fn write(mut p: Pending) {
    let program = p.manifest.program.hash.clone();
    let dir = config().dir.join(format!("{program}-{}", p.id));
    let mut gameplay = p.gameplay.take();
    match finish_package(&dir, p) {
        Ok(m) => {
            if let Some(admission) = gameplay.as_mut() {
                admission.written();
            }
            outcomes::written(&program, Ok(()));
            tracing::info!(program, dir = %dir.display(), outputs = m.outputs.len(), "dispatch package: written")
        }
        Err(FinishError::NoDispatch) => outcomes::retry(&program, "an indirect record with zero groups"),
        Err(FinishError::Feedback(why)) => outcomes::retry(&program, &why),
        Err(FinishError::Lost(why)) => {
            lost(&program, &why, gameplay.is_some());
            tracing::warn!(program, dir = %dir.display(), "dispatch package: not written, {why}")
        }
    }
}

#[derive(Debug)]
enum FinishError {
    NoDispatch,
    Feedback(Refused),
    Lost(Refused),
}

fn finish_package(dir: &Path, p: Pending) -> Result<Manifest, FinishError> {
    let program = &p.manifest.program.hash;
    let mut data = std::ptr::null_mut();
    // SAFETY: a read-back buffer whose copies have run.
    if unsafe { p.readback.Map(0, None, Some(&mut data)) }.is_err() || data.is_null() {
        return Err(FinishError::Lost("its read-back could not be mapped".into()));
    }
    // SAFETY: the buffer's whole width, mapped above.
    let bytes = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), p.readback.GetDesc().Width as usize) };
    let draws = p.manifest.draw.is_some();
    let calls = outcomes::calls_in(program, p.frame, draws);
    let written = (|| {
        let mut manifest = p.manifest;
        manifest.capture.insert("submission".to_owned(), p.ordinal.unwrap_or(0).to_string());
        manifest.capture.insert("frame".to_owned(), p.frame.to_string());
        if let Some(at) = p.indirect {
            let groups = record(bytes, at).ok_or_else(|| FinishError::Lost("its indirect record is incomplete".into()))?;
            if groups.contains(&0) {
                return Err(FinishError::NoDispatch);
            }
            manifest.dispatch = Some(groups);
            manifest.capture.insert("indirect".to_owned(), "true".to_owned());
        }
        if let Some(proof) = &p.feedback {
            let count = proof.certify(&manifest.heap.views).map_err(FinishError::Feedback)?;
            manifest.capture.insert("descriptor_feedback_slots".to_owned(), count.to_string());
        }
        if let Some(n) = calls {
            let key = if draws { "draws_in_frame" } else { "dispatches_in_frame" };
            manifest.capture.insert(key.to_owned(), n.to_string());
            let complete = crate::queue::presented() > p.frame;
            manifest.capture.insert("frame_complete".to_owned(), complete.to_string());
        }
        let programs = viper_capture::capture::Programs {
            dxil: &p.dxil,
            console: Some(&p.console),
            partner: p.partner.as_ref().map(|(dxil, console)| (&dxil[..], Some(&console[..]))),
        };
        viper_capture::capture::write(dir, manifest, &p.copied, programs, bytes).map_err(FinishError::Lost)
    })();
    // SAFETY: mapped above; nothing written.
    unsafe { p.readback.Unmap(0, Some(&D3D12_RANGE { Begin: 0, End: 0 })) };
    written
}

/// The groups of an indirect dispatch's record read back at `at`.
fn record(bytes: &[u8], at: u64) -> Option<[u32; 3]> {
    let words = bytes.get(at as usize..(at + RECORD) as usize)?;
    let word = |i: usize| u32::from_le_bytes([words[i], words[i + 1], words[i + 2], words[i + 3]]);
    Some([word(0), word(4), word(8)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_a_watched_program_the_hooks_note_nothing() {
        if std::env::var_os("LARP_RECORD").is_some() {
            return;
        }
        assert!(!noting());
        assert!(!super::super::names_watched("0123456789abcdef:p"));
        let at = D3D12_CPU_DESCRIPTOR_HANDLE { ptr: 0x1000 };
        note_srv(at, None, None, None);
        note_uav(at, None, None, None);
        note_cbv(at, None, &D3D12_CONSTANT_BUFFER_VIEW_DESC::default());
        note_sampler(at, &D3D12_SAMPLER_DESC::default());
        note_held(at, None);
        assert!(lock(&NOTES).is_none());
        assert!(lock(&HELD).is_none());
    }

    #[test]
    fn an_indirect_record_reads_its_three_groups() {
        let mut bytes = vec![0u8; 32];
        for (i, groups) in [7u32, 1, 3].into_iter().enumerate() {
            bytes[16 + 4 * i..20 + 4 * i].copy_from_slice(&groups.to_le_bytes());
        }
        assert_eq!(record(&bytes, 16), Some([7, 1, 3]));
        assert_eq!(record(&bytes, 24), None);
    }
}

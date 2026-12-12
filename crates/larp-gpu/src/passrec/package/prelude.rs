use super::*;

pub(super) fn recording_candidates(
    list: &HostList,
    planned: &[Planned],
    before: &[Copied],
    call: &Call<'_>,
) -> Result<Vec<usize>, Refused> {
    if !matches!(call, Call::Groups(..) | Call::Indirect(..)) {
        return Ok(Vec::new());
    }
    let mut deferred = Vec::new();
    for (index, (p, copy)) in planned.iter().zip(before).enumerate() {
        let (Some(TextureSource::Title(texture)), Copied::Texture { before: rows, .. }) =
            (&p.texture, copy)
        else {
            continue;
        };
        // SAFETY: the capture plan owns the live resource.
        let desc = unsafe { p.resource.GetDesc() };
        if !desc.Flags.contains(D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL)
            || p.written
            || p.uav
            || texture.rest().is_some()
            || list.last_use(texture) != Some(crate::host::TEXTURE_READ)
            || list
                .capture_layouts_declared(texture, rows.len())?
                .is_some()
        {
            continue;
        }
        list.capture_prefix_unchanged(texture)?;
        deferred.push(index);
    }
    Ok(deferred)
}

struct PreludeCopy {
    source: ID3D12Resource,
    destination: ID3D12Resource,
    copy: TextureCopy,
}

pub(crate) struct PreparedPrelude {
    packages: Vec<u64>,
    copies: Vec<PreludeCopy>,
    moves: Vec<usize>,
}

impl PreparedPrelude {
    pub(crate) fn record(&self, native: &ID3D12GraphicsCommandList) -> Result<(), &'static str> {
        use crate::barriers::{Wait, wait_capture_prelude};

        let list = native
            .cast::<ID3D12GraphicsCommandList7>()
            .map_err(|_| "a capture prelude has no enhanced barriers")?;
        wait_capture_prelude(&list, Wait::Dump);
        for copy in &self.copies {
            record_texture_copy(native, &copy.source, &copy.destination, &copy.copy);
        }
        wait_capture_prelude(&list, Wait::CopyAfter);
        Ok(())
    }

    pub(crate) fn moves(&self) -> &[usize] {
        &self.moves
    }

    pub(crate) fn finish(self, result: Result<(), &'static str>) {
        let mut pending = lock(&PENDING);
        pending.retain_mut(|p| {
            if !self.packages.contains(&p.id) {
                return true;
            }
            match result {
                Ok(()) => {
                    p.deferred_depth.clear();
                    true
                }
                Err(why) => {
                    outcomes::retry(&p.manifest.program.hash, why);
                    false
                }
            }
        });
    }
}

/// At the planning point for the native submission, before the title list. Earlier
/// lists in this batch already have a physical position but may not yet be enqueued.
pub(crate) fn prepare_prelude(
    list: &HostList,
    device: &ID3D12Device,
    queue: usize,
    previous: &[&HostList],
    order_other: impl FnOnce() -> Result<u64, &'static str>,
) -> Option<PreparedPrelude> {
    let mut pending = lock(&PENDING);
    let needs_prelude = |p: &Pending| p.list == list.id() && !p.deferred_depth.is_empty();
    if !pending.iter().any(needs_prelude) {
        return None;
    }
    let other_ordered_through = order_other();
    let mut prelude = PreparedPrelude {
        packages: Vec::new(),
        copies: Vec::new(),
        moves: Vec::new(),
    };
    pending.retain(|p| {
        if !needs_prelude(p) {
            return true;
        }
        let other_ordered_through = match other_ordered_through {
            Ok(fence) => fence,
            Err(why) => {
                outcomes::retry(&p.manifest.program.hash, why);
                return false;
            }
        };
        let copies: Result<Vec<_>, _> = p
            .deferred_depth
            .iter()
            .map(|&i| {
                prepare_depth_copy(
                    p,
                    i,
                    |owner, count| list.capture_layouts_before(owner, count, queue, other_ordered_through, previous),
                    device,
                )
            })
            .collect();
        match copies {
            Ok(copies) => {
                prelude.packages.push(p.id);
                for (copy, key) in copies {
                    if !copy.copy.barriers[0].is_empty() && !prelude.moves.contains(&key) {
                        prelude.moves.push(key);
                    }
                    prelude.copies.push(copy);
                }
                true
            }
            Err(why) => {
                outcomes::retry(&p.manifest.program.hash, &why);
                false
            }
        }
    });
    (!prelude.packages.is_empty()).then_some(prelude)
}

fn prepare_depth_copy(
    p: &Pending,
    index: usize,
    layouts_at_submission: impl FnOnce(&Arc<HostTexture>, usize) -> Result<Vec<u32>, &'static str>,
    device: &ID3D12Device,
) -> Result<(PreludeCopy, usize), Refused> {
    let planned = &p.planned[index];
    let (Some(TextureSource::Title(owner)), Copied::Texture { before: rows, .. }) =
        (&planned.texture, &p.copied[index])
    else {
        return Err("a deferred depth copy has no live texture or footprints".into());
    };
    let layouts = layouts_at_submission(owner, rows.len())?;
    if layouts.len() != rows.len() {
        return Err("its depth layout proof omits subresources at submission".into());
    }
    // SAFETY: the pending package owns both live resources.
    let desc = unsafe { planned.resource.GetDesc() };
    let bytes = buffer_width(&p.readback).ok_or("its read-back is not a buffer")?;
    let footprints = fit_texture_footprints(device, &desc, rows, bytes)?;
    let barriers = depth_copy_barriers(&planned.resource, &layouts)?;
    let copy = TextureCopy {
        barriers,
        legacy: None,
        footprints,
    };
    Ok((
        PreludeCopy {
            source: planned.resource.clone(),
            destination: p.readback.clone(),
            copy,
        },
        Arc::as_ptr(owner) as usize,
    ))
}

use std::collections::{BTreeMap, HashMap};

use super::*;

const FRAMES_PER_PROGRAM: u8 = 12;
const MAX_REASONS: usize = 24;
static SAMPLES: Mutex<Option<HashMap<String, (u64, u8)>>> = Mutex::new(None);

pub(super) fn sample(program: &str) -> bool {
    let frame = crate::queue::presented();
    let mut samples = lock(&SAMPLES);
    let samples = samples.get_or_insert_with(HashMap::new);
    let sampled = samples.entry(program.to_owned()).or_insert((u64::MAX, 0));
    if sampled.0 == frame || sampled.1 == FRAMES_PER_PROGRAM {
        return false;
    }
    *sampled = (frame, sampled.1 + 1);
    true
}

#[derive(Default)]
struct Report {
    verified: usize,
    refused: usize,
    blocked: usize,
    reasons: BTreeMap<String, usize>,
}

impl Report {
    fn check<T>(&mut self, probe: Result<T, Refused>) -> Option<T> {
        match probe {
            Ok(value) => {
                self.verified += 1;
                Some(value)
            }
            Err(why) => {
                self.refused += 1;
                if self.reasons.len() < MAX_REASONS || self.reasons.contains_key(&why) {
                    *self.reasons.entry(why).or_default() += 1;
                }
                None
            }
        }
    }
}

struct Preflight<'a> {
    device: &'a ID3D12Device,
    list: &'a HostList,
    single_queue: bool,
}

impl Preflight<'_> {
    fn resource(&self, planned: &Planned) -> Result<(), Refused> {
        if let Some(width) = buffer_width(&planned.resource) {
            return if planned
                .extents
                .iter()
                .all(|&(at, bytes)| bytes == 0 || copy_fits(at, bytes, width))
            {
                Ok(())
            } else {
                Err("a recorded buffer range outside its source".into())
            };
        }
        let entry = texture_entry(self.device, planned)?;
        let d = viper_capture::d3d12::texture_desc(&entry).ok_or("a texture too large")?;
        let (laid_out, bytes) = footprints(self.device, &d, 0)?;
        let rows: Vec<Rows> = laid_out
            .into_iter()
            .map(|(f, rows, _)| Rows {
                at: f.Offset,
                pitch: u64::from(f.Footprint.RowPitch),
                rows,
                slices: f.Footprint.Depth,
            })
            .collect();
        let copy = prepare_texture(
            self.device,
            self.list,
            planned,
            &rows,
            bytes.max(ALIGN),
            self.single_queue,
        );
        if let Err(why) = copy {
            if let Some(TextureSource::Title(texture)) = &planned.texture {
                let [mips, slices, planes] = texture.shape();
                let enqueued = texture.enqueued_layouts();
                let mut layouts = Vec::new();
                let mut queues = Vec::new();
                let mut unavailable = Vec::new();
                for (_, observed) in &enqueued {
                    if let Some(observed) = observed {
                        layouts.push(observed.layout);
                        queues.push(observed.submitted.queue);
                        unavailable.extend(observed.unavailable);
                    }
                }
                layouts.sort_unstable();
                layouts.dedup();
                queues.sort_unstable();
                queues.dedup();
                unavailable.sort_unstable();
                unavailable.dedup();
                tracing::debug!(format = d.Format.0, ?enqueued, "capture audit: enqueued texture declarations observed while recording");
                return Err(format!(
                    "{why} [format {}, mips {mips}, slices {slices}, planes {planes}, enqueued layouts {layouts:?}, host queues {queues:?}, unavailable {unavailable:?}]",
                    d.Format.0
                ));
            }
            return Err(why);
        }
        Ok(())
    }

    fn resources(&self, report: &mut Report, plan: &Plan, location: &str) {
        for p in &plan.resources {
            report.check(
                self.resource(p)
                    .map_err(|why| format!("{location} copy: {why}")),
            );
        }
    }

    /// The partially resolved views are never put into a package. Start a fresh plan
    /// per root or slot so a failed resolver cannot affect unrelated checks.
    fn bindings(&self, report: &mut Report, stages: &[Stage], parameters: Option<&[Parameter]>, b: &Bound) -> bool {
        let heap_view = larp_shader::emit::heap_view_slot();
        let (mut slots, in_place) = listed(&b.words, heap_view);
        let mut complete = parameters.is_some();
        for stage in stages {
            complete &= report.check(dependencies::slots(stage, b, &mut slots)).is_some();
        }
        if let Some(parameters) = parameters {
            for (i, parameter) in parameters.iter().enumerate() {
                let mut scratch = Plan::default();
                match report.check(argument(&mut scratch, b, parameter, i)) {
                    Some(Argument::Table(slot)) => slots.push(slot),
                    Some(_) => self.resources(report, &scratch, &format!("root {i}")),
                    None => {
                        complete = false;
                        report.blocked += 1;
                    }
                }
            }
        } else {
            report.blocked += 1;
        }
        slots.sort_unstable();
        slots.dedup();
        let Some(heap) = b.views else {
            report.check::<()>(Err("no view heap bound".into()));
            report.blocked += slots.len();
            return false;
        };
        let finished = crate::host::finished();
        for (slot, note) in notes(heap, slots.into_iter()) {
            let mut scratch = Plan::default();
            let Some(view) = report.check(resolve_slot(
                &mut scratch,
                heap,
                slot,
                note,
                heap_view,
                finished,
                false,
            )) else {
                complete = false;
                report.blocked += 1;
                continue;
            };
            if slot == heap_view {
                let added = read_in_place(&mut scratch, &view, &in_place);
                if report.check(added).is_none() {
                    complete = false;
                    report.blocked += 1;
                    continue;
                }
            }
            self.resources(report, &scratch, &format!("slot {slot}"));
        }
        complete
    }
}

fn indirect_record(call: &Call<'_>) -> Result<(), Refused> {
    if let Call::Indirect(from, offset) = call
        && !buffer_width(from).is_some_and(|width| copy_fits(*offset, RECORD, width))
    {
        return Err("an indirect record outside its source buffer".into());
    }
    Ok(())
}

pub(super) fn inspect(
    p: &HostPipeline,
    stage: &Stage,
    list: &HostList,
    call: &Call<'_>,
    b: &Bound<'_>,
) {
    let Some(host) = crate::host::host() else {
        return;
    };
    let preflight = Preflight {
        device: &host.device,
        list,
        single_queue: single_graphics_queue(),
    };
    let mut report = Report::default();
    let pipeline = report
        .check(unpackaged(p).map_or(Ok(()), |why| Err(why.to_owned())))
        .is_some();
    let command = match call {
        Call::Unpackaged(_, why) => Err((*why).to_owned()),
        _ => indirect_record(call),
    };
    let command = report.check(command).is_some();
    let root = report.check(viper_capture::d3d12::root_layout(&p.root_blob));
    let bound = preflight.bindings(
        &mut report,
        &p.stages,
        root.as_ref().map(|r| r.parameters.as_slice()),
        b,
    );
    let draw = b.draw.as_ref().is_none_or(|d| {
        let mut scratch = Plan::default();
        if report
            .check(draws::draw(&mut scratch, p, stage, d))
            .is_some()
        {
            preflight.resources(&mut report, &scratch, "draw");
            true
        } else {
            report.blocked += 1;
            false
        }
    });
    let groups = match call {
        Call::Groups(groups) => Some(*groups),
        _ => None,
    };
    if pipeline && command && bound && draw {
        let aggregate =
            plan(preflight.device, p, stage, b, groups, None).and_then(|(manifest, resources, _)| {
                let (_, _, bytes) = layout(preflight.device, &resources, &manifest)?;
                let bytes = bytes
                    + if matches!(call, Call::Indirect(..)) {
                        RECORD
                    } else {
                        0
                    };
                if bytes > config().cap {
                    return Err(format!(
                        "aggregate: {} MiB to copy, past LARP_RECORD_PACKAGE_MB",
                        bytes >> 20
                    ));
                }
                Ok(())
            });
        report.check(aggregate);
    } else {
        report.blocked += 1;
    }
    let reasons = report
        .reasons
        .into_iter()
        .map(|(why, count)| format!("{why} ({count})"))
        .collect::<Vec<_>>()
        .join(" | ");
    tracing::info!(
        program = stage.shader.hash, kind = ?call.kind(), frame = crate::queue::presented(),
        verified = report.verified, refused = report.refused, blocked = report.blocked,
        "package audit (no copies): {reasons}",
    );
}

#[cfg(test)]
mod tests {
    use super::super::event_copy_tests::{committed, warp};
    use super::*;
    use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;

    #[test]
    fn keeps_independent_refusals_and_successes_before_any_emission() {
        // SAFETY: the live local WARP device and list are used for CPU preflight only.
        unsafe {
            let mut device = None;
            D3D12CreateDevice(&warp(), D3D_FEATURE_LEVEL_12_0, &mut device).unwrap();
            let device: ID3D12Device = device.unwrap();
            let allocator: ID3D12CommandAllocator = device
                .CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)
                .unwrap();
            let list = device
                .CreateCommandList(
                    0,
                    D3D12_COMMAND_LIST_TYPE_DIRECT,
                    &allocator,
                    None::<&ID3D12PipelineState>,
                )
                .unwrap();
            let list = HostList::from_d3d12(list, None).unwrap();
            let preflight = Preflight {
                device: &device,
                list: &list,
                single_queue: true,
            };
            let args = committed(
                &device,
                D3D12_HEAP_TYPE_UPLOAD,
                &D3D12_RESOURCE_DESC {
                    Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                    Width: 16,
                    Height: 1,
                    DepthOrArraySize: 1,
                    MipLevels: 1,
                    SampleDesc: windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                    ..Default::default()
                },
                D3D12_RESOURCE_STATE_GENERIC_READ,
            );
            let mut report = Report::default();
            let b = Bound {
                roots: vec![Root::Constants(vec![7]), Root::Srv(1)],
                words: vec![3],
                views: None,
                samplers: None,
                buffers: Vec::new(),
                draw: None,
            };
            let params = [
                Parameter::Constants {
                    register: 0,
                    space: 0,
                    count: 1,
                },
                Parameter::Srv {
                    register: 1,
                    space: 0,
                    flags: 0,
                },
            ];
            assert!(!preflight.bindings(&mut report, &[], Some(&params), &b));
            assert!(
                report
                    .check(indirect_record(&Call::Indirect(&args, 8)))
                    .is_none()
            );
            assert_eq!(report.verified, 1);
            assert_eq!(report.refused, 3);
            assert_eq!(report.blocked, 2);
            assert!(
                report
                    .reasons
                    .contains_key("root 1: a view in no known buffer")
            );
            assert!(report.reasons.contains_key("no view heap bound"));
            assert!(
                report
                    .reasons
                    .contains_key("an indirect record outside its source buffer")
            );
        }
    }
}

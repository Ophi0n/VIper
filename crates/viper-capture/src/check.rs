//! What a manifest must hold to be replayed: arguments that match their parameters,
//! views and tables inside their heaps and resources, blobs as long as what they fill, and
//! for a draw its own state ([`crate::draw::check`]).

use std::collections::HashSet;

use crate::draw::{self, DRAW_SCHEMA};
use crate::manifest::*;

type Result<T = ()> = std::result::Result<T, String>;

/// The most thread groups D3D12 runs in one dimension.
const MOST_GROUPS: u32 = 65_535;

pub fn manifest(m: &Manifest) -> Result {
    call(m)?;
    hex(&m.translation.dxil, "the DXIL's blob")?;
    if let Some(console) = &m.translation.console {
        hex(console, "the console program's blob")?;
    }
    for (i, r) in m.resources.iter().enumerate() {
        resource(r).map_err(|e| format!("resource {i}: {e}"))?;
    }
    root(&m.root)?;
    for (i, v) in m.heap.views.iter().enumerate() {
        view(m, v).map_err(|e| format!("view {i} (slot {}): {e}", v.slot))?;
    }
    unique(
        m.heap.views.iter().map(|v| v.slot),
        m.heap.size,
        "view heap",
    )?;
    unique(
        m.samplers.samplers.iter().map(|s| s.slot),
        m.samplers.size,
        "sampler heap",
    )?;
    arguments(m)?;
    if let Some(d) = &m.draw {
        draw::check(m, d)?;
    }
    outputs(m)
}

/// The schema, the stage and the call agree: a dispatch of compute groups, or a draw.
fn call(m: &Manifest) -> Result {
    match (m.schema.as_str(), m.program.stage.as_str()) {
        (SCHEMA, "compute") | (DRAW_SCHEMA, "vertex" | "pixel") => {}
        (SCHEMA | DRAW_SCHEMA, stage) => {
            return Err(format!(
                "stage {stage:?} in a {:?} package: compute dispatches, vertex or pixel draws",
                m.schema
            ));
        }
        (schema, _) => {
            return Err(format!(
                "schema {schema:?}: this reader knows {SCHEMA:?} and {DRAW_SCHEMA:?} only"
            ));
        }
    }
    match (&m.dispatch, &m.draw, m.schema == SCHEMA) {
        (Some(groups), None, true) => {
            if let Some(n) = groups.iter().find(|n| !(1..=MOST_GROUPS).contains(*n)) {
                return Err(format!(
                    "dispatch of {n} groups in a dimension: 1 to {MOST_GROUPS}"
                ));
            }
            Ok(())
        }
        (None, Some(_), false) => Ok(()),
        _ => Err(format!(
            "a {:?} package holds a dispatch's groups or a draw's state, the one its schema says",
            m.schema
        )),
    }
}

pub(crate) fn hex(text: &str, what: &str) -> Result {
    let ok = text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    if ok {
        Ok(())
    } else {
        Err(format!("{what} {text:?} is no BLAKE3 in lowercase hex"))
    }
}

fn resource(r: &Resource) -> Result {
    match r {
        Resource::Buffer { bytes, ranges, .. } => {
            if *bytes == 0 {
                return Err("an empty buffer".to_owned());
            }
            let mut end = 0;
            for s in ranges {
                if s.offset < end || s.bytes == 0 || s.offset + s.bytes > *bytes {
                    return Err(format!(
                        "range {}+{}: ranges are in order, apart, not empty and inside the {bytes} bytes",
                        s.offset, s.bytes
                    ));
                }
                end = s.offset + s.bytes;
                s.blob
                    .as_deref()
                    .map_or(Ok(()), |b| hex(b, "a range's blob"))?;
            }
            Ok(())
        }
        Resource::Texture {
            dimension,
            width,
            height,
            layers,
            mips,
            planes,
            subresources,
            ..
        } => {
            if *width == 0 || *height == 0 || *layers == 0 || *mips == 0 || *planes == 0 {
                return Err("a texture with a side, a layer, mip or plane count of zero".to_owned());
            }
            if *dimension == TextureDimension::One && *height != 1 {
                return Err("a 1D texture of more than one row".to_owned());
            }
            let count = if *dimension == TextureDimension::Three {
                mips * planes
            } else {
                mips * layers * planes
            };
            if subresources.len() != count as usize {
                return Err(format!(
                    "{} subresources where it has {count}",
                    subresources.len()
                ));
            }
            for s in subresources {
                s.blob
                    .as_deref()
                    .map_or(Ok(()), |b| hex(b, "a subresource's blob"))?;
            }
            Ok(())
        }
    }
}

/// `D3D12_SHADER_VISIBILITY_MESH`, the last.
const MESH: u32 = 7;
/// The registers of a range past which its claim is not walked one by one.
const MOST_CLAIMED: u32 = 1 << 16;

/// The stages a `D3D12_SHADER_VISIBILITY` reaches: every one for `ALL`.
fn stages(visibility: u32) -> std::ops::RangeInclusive<u32> {
    if visibility == 0 {
        1..=MESH
    } else {
        visibility..=visibility
    }
}

fn root(r: &RootLayout) -> Result {
    let declared = r.parameters.len() + r.static_samplers.len();
    if !r.visibility.is_empty() && r.visibility.len() != declared {
        return Err(format!(
            "{} visibilities for {declared} parameters and static samplers",
            r.visibility.len()
        ));
    }
    if let Some(v) = r.visibility.iter().find(|&&v| v > MESH) {
        return Err(format!("shader visibility {v}"));
    }
    let mut registers = HashSet::new();
    let mut claim = |i: usize, class: char, space: u32, first: u32, count: u32| -> Result {
        let last = first.saturating_add(count.clamp(1, MOST_CLAIMED));
        for stage in stages(r.visibility_of(i)) {
            for register in first..last {
                if !registers.insert((class, space, register, stage)) {
                    return Err(format!("{class}{register} space{space} is declared twice"));
                }
            }
        }
        Ok(())
    };
    for (i, p) in r.parameters.iter().enumerate() {
        match p {
            Parameter::Constants {
                register,
                space,
                count,
            } => {
                if *count == 0 {
                    return Err("root constants of no dword".to_owned());
                }
                claim(i, 'b', *space, *register, 1)?;
            }
            Parameter::Cbv {
                register, space, ..
            } => claim(i, 'b', *space, *register, 1)?,
            Parameter::Srv {
                register, space, ..
            } => claim(i, 't', *space, *register, 1)?,
            Parameter::Uav {
                register, space, ..
            } => claim(i, 'u', *space, *register, 1)?,
            Parameter::Table { ranges } => {
                if ranges.is_empty() {
                    return Err("a table of no range".to_owned());
                }
                let samplers = ranges
                    .iter()
                    .filter(|g| g.kind == RangeKind::Sampler)
                    .count();
                if samplers != 0 && samplers != ranges.len() {
                    return Err("a table of samplers and views at once".to_owned());
                }
                for g in ranges {
                    claim(i, class(g.kind), g.space, g.register, g.count)?;
                }
            }
        }
    }
    for (n, s) in r.static_samplers.iter().enumerate() {
        claim(r.parameters.len() + n, 's', s.space, s.register, 1)?;
    }
    Ok(())
}

fn class(kind: RangeKind) -> char {
    match kind {
        RangeKind::Srv => 't',
        RangeKind::Uav => 'u',
        RangeKind::Cbv => 'b',
        RangeKind::Sampler => 's',
    }
}

fn unique(slots: impl Iterator<Item = u32>, size: u32, what: &str) -> Result {
    let mut seen = HashSet::new();
    for slot in slots {
        if slot >= size {
            return Err(format!("{what}: slot {slot} past its {size} slots"));
        }
        if !seen.insert(slot) {
            return Err(format!("{what}: slot {slot} twice"));
        }
    }
    Ok(())
}

/// The bytes of one element of a typed buffer view of `format`, for the formats whose
/// size is plain; none for the others (their views are not bounded here).
pub fn format_bytes(format: u32) -> Option<u64> {
    match format {
        1..=4 => Some(16),
        5..=8 => Some(12),
        9..=18 => Some(8),
        23..=43 | 87..=93 => Some(4),
        48..=59 => Some(2),
        60..=65 => Some(1),
        _ => None,
    }
}

fn buffer_of(m: &Manifest, resource: u32) -> Result<(u64, bool)> {
    match m.resources.get(resource as usize) {
        Some(Resource::Buffer { bytes, uav, .. }) => Ok((*bytes, *uav)),
        Some(_) => Err(format!(
            "resource {resource} is a texture where a buffer is viewed"
        )),
        None => Err(format!("resource {resource} is not in the package")),
    }
}

fn texture_of(m: &Manifest, resource: u32) -> Result<(u32, u32, bool)> {
    match m.resources.get(resource as usize) {
        Some(Resource::Texture {
            mips, layers, uav, ..
        }) => Ok((*mips, *layers, *uav)),
        Some(_) => Err(format!(
            "resource {resource} is a buffer where a texture is viewed"
        )),
        None => Err(format!("resource {resource} is not in the package")),
    }
}

fn buffer_view(
    m: &Manifest,
    resource: u32,
    format: u32,
    first: u64,
    elements: u32,
    stride: u32,
    raw: bool,
) -> Result<bool> {
    let (bytes, uav) = buffer_of(m, resource)?;
    let element = if raw {
        Some(4)
    } else if stride != 0 {
        Some(u64::from(stride))
    } else {
        format_bytes(format)
    };
    if let Some(element) = element
        && (first + u64::from(elements)) * element > bytes
    {
        return Err(format!(
            "elements {first}+{elements} of {element} bytes past the buffer's {bytes} bytes"
        ));
    }
    Ok(uav)
}

fn view(m: &Manifest, v: &HeapView) -> Result {
    match v.view {
        View::Cbv {
            resource,
            offset,
            bytes,
        } => {
            let (size, _) = buffer_of(m, resource)?;
            if offset % 256 != 0 || bytes == 0 || offset + u64::from(bytes) > size {
                return Err(format!(
                    "constant view {offset}+{bytes}: on 256 bytes, not empty, inside {size} bytes"
                ));
            }
        }
        View::SrvBuffer {
            resource,
            format,
            first,
            elements,
            stride,
            raw,
        } => {
            buffer_view(m, resource, format, first, elements, stride, raw)?;
        }
        View::UavBuffer {
            resource,
            format,
            first,
            elements,
            stride,
            raw,
        } => {
            if !buffer_view(m, resource, format, first, elements, stride, raw)? {
                return Err(format!(
                    "an unordered view of resource {resource}, which is not writable"
                ));
            }
        }
        View::SrvTexture {
            resource,
            mips,
            slices,
            ..
        } => {
            let (count, layers, _) = texture_of(m, resource)?;
            let all_mips = mips[1] == u32::MAX;
            if mips[0] >= count
                || (!all_mips && mips[0] + mips[1] > count)
                || slices[0] + slices[1] > layers.max(1)
            {
                return Err(format!(
                    "mips {mips:?} and slices {slices:?} past the texture's {count} and {layers}"
                ));
            }
        }
        View::UavTexture {
            resource,
            mip,
            slices,
            ..
        } => {
            let (count, layers, uav) = texture_of(m, resource)?;
            if !uav {
                return Err(format!(
                    "an unordered view of resource {resource}, which is not writable"
                ));
            }
            if mip >= count || slices[0] + slices[1] > layers.max(1) {
                return Err(format!(
                    "mip {mip} and slices {slices:?} past the texture's {count} and {layers}"
                ));
            }
        }
        View::NullCbv | View::NullSrv { .. } | View::NullUav { .. } => {}
    }
    Ok(())
}

fn arguments(m: &Manifest) -> Result {
    let params = &m.root.parameters;
    if m.arguments.len() != params.len() {
        return Err(format!(
            "{} arguments for {} root parameters",
            m.arguments.len(),
            params.len()
        ));
    }
    for (i, (p, a)) in params.iter().zip(&m.arguments).enumerate() {
        argument(m, p, a).map_err(|e| format!("argument {i}: {e}"))?;
    }
    Ok(())
}

fn argument(m: &Manifest, p: &Parameter, a: &Argument) -> Result {
    match (p, a) {
        (Parameter::Constants { count, .. }, Argument::Constants(values))
            if values.len() == *count as usize =>
        {
            Ok(())
        }
        (Parameter::Constants { count, .. }, Argument::Constants(values)) => {
            Err(format!("{} constants for {count}", values.len()))
        }
        (
            Parameter::Cbv { .. } | Parameter::Srv { .. } | Parameter::Uav { .. },
            Argument::View { resource, offset },
        ) => {
            let Some(resource) = resource else {
                return Ok(());
            };
            let (bytes, uav) = buffer_of(m, *resource)?;
            let align = if matches!(p, Parameter::Cbv { .. }) {
                256
            } else {
                4
            };
            if offset % align != 0 || *offset >= bytes {
                return Err(format!(
                    "root view at {offset}: on {align} bytes, inside {bytes} bytes"
                ));
            }
            if matches!(p, Parameter::Uav { .. }) && !uav {
                return Err(format!(
                    "a root UAV of resource {resource}, which is not writable"
                ));
            }
            Ok(())
        }
        (Parameter::Table { ranges }, Argument::Table(slot)) => {
            let samplers = ranges[0].kind == RangeKind::Sampler;
            let size = if samplers {
                m.samplers.size
            } else {
                m.heap.size
            };
            let end = ranges
                .iter()
                .map(|g| u64::from(*slot) + u64::from(g.offset) + u64::from(g.count))
                .max()
                .unwrap_or(0);
            if end > u64::from(size) {
                return Err(format!(
                    "a table at slot {slot} reaching slot {end}, past the heap's {size}"
                ));
            }
            Ok(())
        }
        _ => Err(format!("{a:?} for a parameter {p:?}")),
    }
}

/// The resources the dispatch or draw can write: those of its root UAVs and unordered
/// views, and a draw's targets.
pub fn writable(m: &Manifest) -> Vec<u32> {
    let mut all: Vec<u32> = m
        .heap
        .views
        .iter()
        .filter(|v| v.view.writes())
        .filter_map(|v| v.view.resource())
        .collect();
    for (p, a) in m.root.parameters.iter().zip(&m.arguments) {
        if let (
            Parameter::Uav { .. },
            Argument::View {
                resource: Some(r), ..
            },
        ) = (p, a)
        {
            all.push(*r);
        }
    }
    all.extend(m.draw.iter().flat_map(draw::Draw::written));
    all.sort_unstable();
    all.dedup();
    all
}

fn outputs(m: &Manifest) -> Result {
    let writable = writable(m);
    let mut seen = HashSet::new();
    for o in &m.outputs {
        hex(&o.hash, "an output's hash")?;
        if !writable.contains(&o.resource) {
            return Err(format!(
                "output resource {} is not written through any view or target",
                o.resource
            ));
        }
        if !seen.insert(o.resource) {
            return Err(format!("output resource {} twice", o.resource));
        }
    }
    Ok(())
}

//! A capture's last step, apart from the layer: the manifest it planned, with no blob yet,
//! and the read-back of its copies (each resource before the dispatch and, for an output,
//! after it) become a package. Texture rows are read at the adapter's pitch and stored
//! without it.

use std::path::Path;

use crate::manifest::{Manifest, Output, Resource};
use crate::package::Writer;
use crate::verdict::output_hash;

/// Where a subresource's rows lie in the read-back: from `at`, `pitch` bytes apart,
/// `rows` rows a slice, `slices` slices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rows {
    pub at: u64,
    pub pitch: u64,
    pub rows: u32,
    pub slices: u32,
}

/// Where a resource's copies lie in the read-back: per buffer range or per subresource,
/// before the dispatch, and after it for an output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Copied {
    Buffer {
        before: Vec<u64>,
        after: Option<Vec<u64>>,
    },
    Texture {
        before: Vec<Rows>,
        after: Option<Vec<Rows>>,
    },
}

fn slice(readback: &[u8], at: u64, len: u64) -> Result<&[u8], String> {
    readback
        .get(at as usize..(at + len) as usize)
        .ok_or_else(|| format!("bytes {at}+{len} past the read-back's {}", readback.len()))
}

/// A subresource's texels without the row padding.
fn texels(readback: &[u8], rows: &Rows, row_bytes: u32) -> Result<Vec<u8>, String> {
    if u64::from(row_bytes) > rows.pitch {
        return Err(format!(
            "rows of {row_bytes} bytes {} bytes apart",
            rows.pitch
        ));
    }
    let mut all = Vec::with_capacity(row_bytes as usize * (rows.rows * rows.slices) as usize);
    for n in 0..u64::from(rows.rows * rows.slices) {
        all.extend_from_slice(slice(
            readback,
            rows.at + n * rows.pitch,
            u64::from(row_bytes),
        )?);
    }
    Ok(all)
}

/// The bytes of resource `r` the copies `places` read back, one part per range or
/// subresource.
fn parts_of(
    r: &Resource,
    readback: &[u8],
    buffer: Option<&[u64]>,
    texture: Option<&[Rows]>,
) -> Result<Vec<Vec<u8>>, String> {
    match r {
        Resource::Buffer { ranges, .. } => {
            let at = buffer.ok_or("a buffer copied as a texture")?;
            if at.len() != ranges.len() {
                return Err(format!("{} copies of {} ranges", at.len(), ranges.len()));
            }
            ranges
                .iter()
                .zip(at)
                .map(|(s, &at)| slice(readback, at, s.bytes).map(<[u8]>::to_vec))
                .collect()
        }
        Resource::Texture { subresources, .. } => {
            let rows = texture.ok_or("a texture copied as a buffer")?;
            if rows.len() != subresources.len() {
                return Err(format!(
                    "{} copies of {} subresources",
                    rows.len(),
                    subresources.len()
                ));
            }
            subresources
                .iter()
                .zip(rows)
                .map(|(s, r)| texels(readback, r, s.row_bytes))
                .collect()
        }
    }
}

/// The programs a package holds: the DXIL it runs and its console program; for a draw,
/// its other stage's DXIL and console program too.
pub struct Programs<'a> {
    pub dxil: &'a [u8],
    pub console: Option<&'a [u8]>,
    pub partner: Option<(&'a [u8], Option<&'a [u8]>)>,
}

/// Writes the package `planned` describes at `dir`: its `programs` as blobs, each
/// resource's contents before the dispatch or draw as its blobs (none where all zeros),
/// and the hash of each output's contents after it.
pub fn write(
    dir: &Path,
    mut planned: Manifest,
    copied: &[Copied],
    programs: Programs,
    readback: &[u8],
) -> Result<Manifest, String> {
    if copied.len() != planned.resources.len() {
        return Err(format!(
            "{} copies for {} resources",
            copied.len(),
            planned.resources.len()
        ));
    }
    let mut w = Writer::create(dir)?;
    planned.translation.dxil = w.blob(programs.dxil)?;
    planned.translation.console = programs.console.map(|c| w.blob(c)).transpose()?;
    let partner = planned.draw.as_mut().and_then(|d| d.partner.as_mut());
    if let (Some(p), Some((dxil, console))) = (partner, programs.partner) {
        p.dxil = w.blob(dxil)?;
        p.console = console.map(|c| w.blob(c)).transpose()?;
    }
    let mut outputs = Vec::new();
    for (i, (r, c)) in planned.resources.iter_mut().zip(copied).enumerate() {
        let (before, after) = match c {
            Copied::Buffer { before, after } => (
                parts_of(r, readback, Some(before), None)?,
                after
                    .as_ref()
                    .map(|a| parts_of(r, readback, Some(a), None))
                    .transpose()?,
            ),
            Copied::Texture { before, after } => (
                parts_of(r, readback, None, Some(before))?,
                after
                    .as_ref()
                    .map(|a| parts_of(r, readback, None, Some(a)))
                    .transpose()?,
            ),
        };
        let mut blobs = Vec::new();
        for part in &before {
            blobs.push(if part.iter().all(|&b| b == 0) {
                None
            } else {
                Some(w.blob(part)?)
            });
        }
        match r {
            Resource::Buffer { ranges, .. } => {
                ranges.iter_mut().zip(blobs).for_each(|(s, b)| s.blob = b)
            }
            Resource::Texture { subresources, .. } => subresources
                .iter_mut()
                .zip(blobs)
                .for_each(|(s, b)| s.blob = b),
        }
        if let Some(after) = after {
            outputs.push(Output {
                resource: i as u32,
                hash: output_hash(after.iter().map(Vec::as_slice)),
            });
        }
    }
    planned.outputs = outputs;
    w.finish(&planned)?;
    Ok(planned)
}

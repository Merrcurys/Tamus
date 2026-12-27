//! Optional single-hop storage. The client always sends and receives an
//! ordinary, byte-identical RSF. A delta references one earlier full RSF,
//! never a delta or a mutable path. ZIP metadata is only an encoding hint.
//!
//! TMD1: magic, u32 count, then (output offset, base offset, byte count)
//! as little-endian u32 triples followed by the literal bytes between runs.
//! Sizes and the final digest come from the original immutable revision.
use super::*;
use crate::storage::MAX_ENTRIES;
use std::{collections::BTreeMap, io::Cursor, ops::Range};

const MAGIC: &[u8; 4] = b"TMD1";
const MIN_COPY: usize = 20;
const MAX_COPIES: usize = 4 * MAX_ENTRIES;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Delta {
    pub(super) base: u64,
    pub(super) bytes: u64,
}

struct Span {
    destination: usize,
    source: usize,
    len: usize,
}

impl Index {
    pub(super) fn validate_deltas(&self) -> Result<()> {
        if self.packed.is_empty() {
            return Ok(());
        }
        ensure!(self.format == COMPACT_VERSION, Problem::Corrupt);
        let mut referenced = std::collections::BTreeSet::new();
        for r in &self.revisions {
            if let Some(delta) = self.packed.get(&r.sha256) {
                let base = self
                    .revisions
                    .get(slot(delta.base)?)
                    .context(Problem::Corrupt)?;
                ensure!(
                    delta.base < r.number
                        && !self.packed.contains_key(&base.sha256)
                        && delta.bytes >= 8
                        && delta.bytes < r.bytes,
                    Problem::Corrupt
                );
                referenced.insert(&r.sha256);
            }
        }
        ensure!(referenced.len() == self.packed.len(), Problem::Corrupt);
        Ok(())
    }

    pub(super) fn size(&self, revision: &Revision) -> u64 {
        self.packed
            .get(&revision.sha256)
            .map_or(revision.bytes, |delta| delta.bytes)
    }

    pub(super) fn checkpoint(&self, before: u64) -> Option<&Revision> {
        (self.format == COMPACT_VERSION).then_some(())?;
        self.revisions
            .get(..slot(before).ok()?)?
            .iter()
            .rev()
            .find(|r| !self.packed.contains_key(&r.sha256))
    }
}

// Split both ZIP regions at entry boundaries. Even a small edit can change
// every subsequent offset in the central directory. Compare bytes from both
// ends of each record to reuse payloads despite shifted offsets or timestamps.
fn records(data: &[u8]) -> Option<BTreeMap<(bool, String), Range<usize>>> {
    let mut zip = zip::ZipArchive::new(Cursor::new(data)).ok()?;
    if zip.len() > MAX_ENTRIES {
        return None;
    }
    let mut offsets = Vec::with_capacity(zip.len() * 2);
    for i in 0..zip.len() {
        let file = zip.by_index_raw(i).ok()?;
        let name = file.name().to_owned();
        offsets.push((
            usize::try_from(file.header_start()).ok()?,
            (false, name.clone()),
        ));
        offsets.push((
            usize::try_from(file.central_header_start()).ok()?,
            (true, name),
        ));
    }
    offsets.sort_unstable_by_key(|r| r.0);
    let mut result = BTreeMap::new();
    let mut end = data.len();
    for (start, key) in offsets.into_iter().rev() {
        if start >= end || result.insert(key, start..end).is_some() {
            return None;
        }
        end = start;
    }
    Some(result)
}

fn spans(base: &[u8], data: &[u8]) -> Option<Vec<Span>> {
    let reference = records(base)?;
    let mut spans = Vec::new();
    for (key, to) in records(data)? {
        let Some(from) = reference.get(&key) else {
            continue;
        };
        let a = &base[from.clone()];
        let b = &data[to.clone()];
        let prefix = a.iter().zip(b).take_while(|(l, r)| l == r).count();
        let suffix = a[prefix..]
            .iter()
            .rev()
            .zip(b[prefix..].iter().rev())
            .take_while(|(l, r)| l == r)
            .count();
        if prefix >= MIN_COPY {
            spans.push(Span {
                destination: to.start,
                source: from.start,
                len: prefix,
            });
        }
        if suffix >= MIN_COPY {
            spans.push(Span {
                destination: to.end - suffix,
                source: from.end - suffix,
                len: suffix,
            });
        }
    }
    spans.sort_unstable_by_key(|span| span.destination);
    let mut merged: Vec<Span> = Vec::new();
    for span in spans {
        if let Some(last) = merged.last_mut()
            && last.destination + last.len == span.destination
            && last.source + last.len == span.source
        {
            last.len += span.len;
        } else {
            merged.push(span);
        }
    }
    Some(merged)
}

pub(super) fn encode(base: &[u8], data: &[u8]) -> Option<Vec<u8>> {
    let spans = spans(base, data)?;
    let saved = spans.iter().map(|s| s.len).sum::<usize>();
    let size = data.len() - saved + 8 + 12 * spans.len();
    // A small saving does not justify another dependency on a checkpoint.
    if size + 1024 > data.len() || size > data.len() * 4 / 5 {
        return None;
    }
    let mut result = Vec::with_capacity(size);
    result.extend_from_slice(MAGIC);
    result.extend_from_slice(&(spans.len() as u32).to_le_bytes());
    for span in &spans {
        for field in [span.destination, span.source, span.len] {
            result.extend_from_slice(&u32::try_from(field).ok()?.to_le_bytes());
        }
    }
    let mut offset = 0;
    for span in spans {
        result.extend_from_slice(&data[offset..span.destination]);
        offset = span.destination + span.len;
    }
    result.extend_from_slice(&data[offset..]);
    Some(result)
}

fn number(input: &mut &[u8]) -> Option<usize> {
    let (bytes, rest) = input.split_first_chunk::<4>()?;
    *input = rest;
    Some(u32::from_le_bytes(*bytes) as usize)
}

pub(super) fn decode(base: &[u8], patch: &[u8], length: u64) -> Result<Vec<u8>> {
    unpack(base, patch, length).context(Problem::Corrupt)
}

fn unpack(base: &[u8], patch: &[u8], length: u64) -> Option<Vec<u8>> {
    if length > MAX_BYTES {
        return None;
    }
    let length = length as usize;
    let mut patch = patch.strip_prefix(MAGIC)?;
    let count = number(&mut patch)?;
    if count == 0 || count > MAX_COPIES {
        return None;
    }
    let (mut spans, mut gaps) = patch.split_at_checked(count * 12)?;
    let mut result = Vec::with_capacity(length);
    for _ in 0..count {
        let dest = number(&mut spans)?;
        let source = number(&mut spans)?;
        let len = number(&mut spans)?;
        if len < MIN_COPY || dest.checked_add(len)? > length {
            return None;
        }
        let (gap, rest) = gaps.split_at_checked(dest.checked_sub(result.len())?)?;
        result.extend_from_slice(gap);
        result.extend_from_slice(base.get(source..source.checked_add(len)?)?);
        gaps = rest;
    }
    if result.len() + gaps.len() != length {
        return None;
    }
    result.extend_from_slice(gaps);
    Some(result)
}

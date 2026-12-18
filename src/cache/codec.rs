//! Binary header/record encoding and table/directory scanning helpers for [super::MatchaCache].

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use redb::{Database, ReadableDatabase, ReadableTable, TableDefinition};
use serde::{Deserialize, Serialize};

use super::policy::method_fp;
use super::{CACHE_CONFIG_TABLE, HEADER_LEN, HEADER_MAGIC};

#[derive(Serialize, Deserialize)]
pub(super) struct ApiEntryMeta {
    pub(super) method: String,
    pub(super) created_ms: u64,
    pub(super) expires_ms: u64,
}

#[derive(Serialize, Deserialize)]
pub(super) struct DiskEntryMeta {
    pub(super) file_name: String,
    pub(super) created_ms: u64,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct EntryHeader {
    pub(super) last_access: u64,
    pub(super) method_fp: u32,
    pub(super) size_bytes: u64,
}

pub(super) fn encode_header(last_access: u64, method_fp: u32, size_bytes: u64) -> [u8; HEADER_LEN] {
    let mut buf = [0u8; HEADER_LEN];
    buf[0..4].copy_from_slice(HEADER_MAGIC);
    buf[4..12].copy_from_slice(&last_access.to_le_bytes());
    buf[12..16].copy_from_slice(&method_fp.to_le_bytes());
    buf[16..24].copy_from_slice(&size_bytes.to_le_bytes());
    buf
}

pub(super) fn decode_header(bytes: &[u8]) -> Option<EntryHeader> {
    if bytes.len() < HEADER_LEN || &bytes[0..4] != HEADER_MAGIC {
        return None;
    }
    let last_access = u64::from_le_bytes(bytes[4..12].try_into().ok()?);
    let method_fp = u32::from_le_bytes(bytes[12..16].try_into().ok()?);
    let size_bytes = u64::from_le_bytes(bytes[16..24].try_into().ok()?);
    Some(EntryHeader {
        last_access,
        method_fp,
        size_bytes,
    })
}

pub(super) fn encode_api_record(
    last_access: u64,
    method: &str,
    created_ms: u64,
    expires_ms: u64,
    payload: &[u8],
) -> Vec<u8> {
    let meta = ApiEntryMeta {
        method: method.to_owned(),
        created_ms,
        expires_ms,
    };
    let meta_bytes = serde_json::to_vec(&meta).unwrap_or_default();
    let header = encode_header(last_access, method_fp(method), payload.len() as u64);
    let mut out = Vec::with_capacity(HEADER_LEN + 4 + meta_bytes.len() + payload.len());
    out.extend_from_slice(&header);
    out.extend_from_slice(&(meta_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&meta_bytes);
    out.extend_from_slice(payload);
    out
}

pub(super) fn decode_api_record(bytes: &[u8]) -> Option<(EntryHeader, ApiEntryMeta, &[u8])> {
    let hdr = decode_header(bytes)?;
    if bytes.len() < HEADER_LEN + 4 {
        return None;
    }
    let meta_len = u32::from_le_bytes(bytes[HEADER_LEN..HEADER_LEN + 4].try_into().ok()?) as usize;
    let meta_start = HEADER_LEN + 4;
    let meta_end = meta_start.checked_add(meta_len)?;
    if meta_end > bytes.len() {
        return None;
    }
    let meta: ApiEntryMeta = serde_json::from_slice(&bytes[meta_start..meta_end]).ok()?;
    Some((hdr, meta, &bytes[meta_end..]))
}

pub(super) fn encode_disk_record(
    last_access: u64,
    size_bytes: u64,
    meta: &DiskEntryMeta,
) -> Vec<u8> {
    let meta_bytes = serde_json::to_vec(meta).unwrap_or_default();
    let header = encode_header(last_access, 0, size_bytes);
    let mut out = Vec::with_capacity(HEADER_LEN + meta_bytes.len());
    out.extend_from_slice(&header);
    out.extend_from_slice(&meta_bytes);
    out
}

pub(super) fn decode_disk_record(bytes: &[u8]) -> Option<(EntryHeader, DiskEntryMeta)> {
    let hdr = decode_header(bytes)?;
    let meta: DiskEntryMeta = serde_json::from_slice(&bytes[HEADER_LEN..]).ok()?;
    Some((hdr, meta))
}

pub(super) fn patch_header_last_access(raw: &[u8], new_access: u64) -> Option<Vec<u8>> {
    if raw.len() < HEADER_LEN || &raw[0..4] != HEADER_MAGIC {
        return None;
    }
    let mut next = raw.to_vec();
    next[4..12].copy_from_slice(&new_access.to_le_bytes());
    Some(next)
}

pub(super) fn saturating_sub_atomic(atom: &AtomicU64, delta: u64) {
    let _ = atom.try_update(Ordering::Relaxed, Ordering::Relaxed, |cur| {
        Some(cur.saturating_sub(delta))
    });
}

pub(super) fn scan_table_totals(
    db: &Database,
    table_def: TableDefinition<&str, &[u8]>,
) -> (u64, u64) {
    let Ok(tx) = db.begin_read() else {
        return (0, 0);
    };
    let Ok(table) = tx.open_table(table_def) else {
        return (0, 0);
    };
    let Ok(iter) = table.iter() else {
        return (0, 0);
    };
    let mut count = 0u64;
    let mut bytes = 0u64;
    for item in iter.flatten() {
        count += 1;
        if let Some(hdr) = decode_header(item.1.value()) {
            bytes = bytes.saturating_add(hdr.size_bytes);
        }
    }
    (count, bytes)
}

pub(super) fn scan_dir_totals(dir: &Path) -> (u64, u64) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return (0, 0);
    };
    let mut count = 0u64;
    let mut bytes = 0u64;
    for entry in entries.flatten() {
        if let Ok(meta) = entry.metadata()
            && meta.is_file()
        {
            count += 1;
            bytes = bytes.saturating_add(meta.len());
        }
    }
    (count, bytes)
}

pub(super) fn read_config_u64(db: &Database, key: &str, default: u64, min: u64, max: u64) -> u64 {
    let Ok(tx) = db.begin_read() else {
        return default;
    };
    let Ok(table) = tx.open_table(CACHE_CONFIG_TABLE) else {
        return default;
    };
    table
        .get(key)
        .ok()
        .flatten()
        .and_then(|v| v.value().parse::<u64>().ok())
        .map(|v| v.clamp(min, max))
        .unwrap_or(default)
}

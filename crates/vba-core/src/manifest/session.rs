//! Explicit, local, checksummed workspace checkpoint. No path references or execution.
use super::{EDIT_LIMIT, Workspace, regular};
use crate::{Error, MAX_FILE, Result, rebuild};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

const MAGIC: &[u8; 8] = b"VBAS\x01\r\n\0";
const HEADER: usize = 8 + 3 * 8 + 32;
const MAX_META: usize = 32 * 1024 * 1024;
const MAX_SESSION: u64 = 2 * MAX_FILE + MAX_META as u64 + HEADER as u64;

/// Only applied designer changes and current code drafts are retained, not undo history.
#[derive(Default)]
pub struct SessionState {
    pub drafts: BTreeMap<usize, String>,
    pub tabs: Vec<usize>,
    pub selected: Option<usize>,
    pub full: bool,
    pub bundle_template: bool,
}

pub struct Session {
    pub work: Workspace,
    pub baseline: Workspace,
    pub state: SessionState,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Draft {
    index: usize,
    body: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Metadata {
    staged: bool,
    baseline_staged: bool,
    tabs: Vec<usize>,
    selected: Option<usize>,
    full: bool,
    bundle_template: bool,
    drafts: Vec<Draft>,
}

fn invalid() -> Error {
    Error::format("invalid workspace session or unsupported version")
}

// A recovery checkpoint can preserve unfinished code, including characters that
// the project's code page cannot encode. Building/exporting still validates it.
fn validate_state(work: &Workspace, state: &SessionState) -> Result<()> {
    let count = work.components().len();
    let mut seen = BTreeSet::new();
    if state.tabs.len() > count
        || state.tabs.iter().any(|&i| i >= count || !seen.insert(i))
        || state.selected.is_some_and(|i| !seen.contains(&i))
    {
        return Err(invalid());
    }
    let mut total = 0usize;
    for (&index, body) in &state.drafts {
        if !work.components().get(index).is_some_and(|c| c.editable) || body.len() > EDIT_LIMIT {
            return Err(invalid());
        }
        total = total.saturating_add(body.len());
        if total > MAX_META {
            return Err(invalid());
        }
    }
    Ok(())
}

pub fn save(
    path: &Path,
    work: &Workspace,
    baseline: &Workspace,
    state: &SessionState,
) -> Result<()> {
    validate_state(work, state)?;
    let meta = Metadata {
        staged: work.staged(),
        baseline_staged: baseline.staged(),
        tabs: state.tabs.clone(),
        selected: state.selected,
        full: state.full,
        bundle_template: state.bundle_template,
        drafts: state
            .drafts
            .iter()
            .map(|(&index, body)| Draft {
                index,
                body: body.clone(),
            })
            .collect(),
    };
    let meta =
        toml::to_string(&meta).map_err(|e| Error::format(format!("session metadata: {e}")))?;
    if meta.len() > MAX_META
        || work.original.len() as u64 > MAX_FILE
        || baseline.original.len() as u64 > MAX_FILE
    {
        return Err(invalid());
    }
    let mut bytes =
        Vec::with_capacity(HEADER + meta.len() + work.original.len() + baseline.original.len());
    bytes.extend_from_slice(MAGIC);
    for n in [meta.len(), work.original.len(), baseline.original.len()] {
        bytes.extend_from_slice(&(n as u64).to_le_bytes());
    }
    // Hash version/lengths and payload together, without including the hash itself.
    let mut digest = Sha256::new();
    digest.update(&bytes);
    for data in [
        meta.as_bytes(),
        work.original.as_slice(),
        baseline.original.as_slice(),
    ] {
        digest.update(data);
    }
    bytes.extend_from_slice(&digest.finalize());
    bytes.extend_from_slice(meta.as_bytes());
    bytes.extend_from_slice(&work.original);
    bytes.extend_from_slice(&baseline.original);
    rebuild::write_output(path, &bytes)
}

pub fn open(path: &Path) -> Result<Session> {
    regular(path)?;
    let bytes = rebuild::load(path, MAX_SESSION)?;
    if bytes.len() < HEADER || &bytes[..8] != MAGIC {
        return Err(invalid());
    }
    let length = |offset: usize| -> Result<usize> {
        let n = u64::from_le_bytes(
            bytes[offset..offset + 8]
                .try_into()
                .map_err(|_| invalid())?,
        );
        usize::try_from(n).map_err(|_| invalid())
    };
    let (meta_len, work_len, baseline_len) = (length(8)?, length(16)?, length(24)?);
    if meta_len > MAX_META
        || work_len as u64 > MAX_FILE
        || baseline_len as u64 > MAX_FILE
        || HEADER
            .checked_add(meta_len)
            .and_then(|n| n.checked_add(work_len))
            .and_then(|n| n.checked_add(baseline_len))
            != Some(bytes.len())
    {
        return Err(invalid());
    }
    let mut digest = Sha256::new();
    digest.update(&bytes[..32]);
    digest.update(&bytes[HEADER..]);
    if digest.finalize()[..] != bytes[32..HEADER] {
        return Err(Error::format("workspace session checksum mismatch"));
    }
    let meta_end = HEADER + meta_len;
    let work_end = meta_end + work_len;
    let meta: Metadata =
        toml::from_str(std::str::from_utf8(&bytes[HEADER..meta_end]).map_err(|_| invalid())?)
            .map_err(|_| invalid())?;
    let work = Workspace::from_bytes(bytes[meta_end..work_end].to_vec(), meta.staged)?;
    let baseline = Workspace::from_bytes(bytes[work_end..].to_vec(), meta.baseline_staged)?;
    let mut drafts = BTreeMap::new();
    for draft in meta.drafts {
        if drafts.insert(draft.index, draft.body).is_some() {
            return Err(invalid());
        }
    }
    let state = SessionState {
        drafts,
        tabs: meta.tabs,
        selected: meta.selected,
        full: meta.full,
        bundle_template: meta.bundle_template,
    };
    validate_state(&work, &state)?;
    Ok(Session {
        work,
        baseline,
        state,
    })
}

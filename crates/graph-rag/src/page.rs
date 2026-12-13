//! Size discipline (service spec §3.3–§3.4, ticket #48): a declared page cap with an envelope
//! reserve, an explicit server-minted state handle plus opaque cursor that expires at the
//! configured TTL, and refusal instead of truncation.
//!
//! A page is measured as the serialized [`ToolResponse`] body; the JSON-RPC envelope is what the
//! reserve pays for. The store keeps the full results it minted handles for — plus their cursors —
//! and nothing else: no session, no implicit state, and a handle is useless without its cursor or
//! on another server.

use crate::response::{Completeness, ENVELOPE_RESERVE_BYTES, ToolResponse};
use crate::transport::usable_payload_bytes;
use std::collections::HashMap;
use std::fmt;

/// The note every page of a multi-page result carries, so a partial answer is never presented
/// as the whole (§3.3).
const PARTIAL_NOTE: &str =
    "partial result: continue with this handle and next_cursor, or narrow the request";
/// The last page of a paged result: it closes the result but came from a state handle.
const FINAL_NOTE: &str = "final page of a paged result: every fact has now been returned";

/// A page is bounded by bytes *and* rows: the §3.4 baseline row budget (`query` LIMIT ≤ 100).
/// Row count alone never sizes a page; it only caps one that the byte budget would let grow.
const PAGE_MAX_FACTS: usize = 100;

/// Page cap and state-handle lifetime.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageConfig {
    /// Declared page cap in bytes, JSON-RPC envelope included.
    pub page_bytes: usize,
    /// Lifetime of a minted state handle, in seconds.
    pub ttl_seconds: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageErrorKind {
    OverCap,
    StateHandleExpired,
    UnknownStateHandle,
    UnknownCursor,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageError {
    kind: PageErrorKind,
    message: String,
    hint: Option<String>,
}

impl PageError {
    fn new(kind: PageErrorKind, message: impl Into<String>, hint: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            hint: Some(hint.into()),
        }
    }

    pub fn kind(&self) -> PageErrorKind {
        self.kind
    }

    pub fn hint(&self) -> Option<&str> {
        self.hint.as_deref()
    }
}

impl fmt::Display for PageError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for PageError {}

struct StoredResult {
    /// The complete result, with its facts in order.
    response: ToolResponse,
    /// The complete result's serialized size, published on every page.
    full_result_bytes: usize,
    expires_at: u64,
}

/// Owns every full result this server has minted a handle for.
pub struct PageStore {
    config: PageConfig,
    results: HashMap<String, StoredResult>,
}

impl PageStore {
    pub fn new(config: PageConfig) -> Self {
        Self {
            config,
            results: HashMap::new(),
        }
    }

    /// Page 1 of one complete result. Mints a handle only when the result does not fit one page.
    pub fn first(
        &mut self,
        response: ToolResponse,
        now_seconds: u64,
    ) -> Result<ToolResponse, PageError> {
        let usable = self.usable();
        if usable == 0 {
            return Err(PageError::new(
                PageErrorKind::OverCap,
                format!(
                    "the declared page cap of {} bytes leaves no usable body after the {} byte envelope reserve",
                    self.config.page_bytes, ENVELOPE_RESERVE_BYTES,
                ),
                "raise the page size above the envelope reserve, or narrow the request",
            ));
        }

        let full_result_bytes = serialized_len(&response);
        let complete = page(&response, 0, response.facts.len(), full_result_bytes, None);
        if response.facts.len() <= PAGE_MAX_FACTS && serialized_len(&complete) <= usable {
            return Ok(complete);
        }

        let handle = mint_handle();
        // Refuse up front: a fact that cannot fit a page on its own would be truncated later.
        for offset in 0..response.facts.len() {
            let alone = page(&response, offset, 1, full_result_bytes, Some(&handle));
            if serialized_len(&alone) > usable {
                return Err(indivisible_fact(usable));
            }
        }

        let first = slice(&response, 0, full_result_bytes, &handle, usable)?;
        self.results.insert(
            handle,
            StoredResult {
                response,
                full_result_bytes,
                expires_at: now_seconds.saturating_add(self.config.ttl_seconds),
            },
        );
        Ok(first)
    }

    /// The next page of a result this store already minted, from the handle and cursor alone.
    pub fn follow(
        &mut self,
        handle: &str,
        cursor: &str,
        now_seconds: u64,
    ) -> Result<ToolResponse, PageError> {
        let Some(stored) = self.results.get(handle) else {
            return Err(PageError::new(
                PageErrorKind::UnknownStateHandle,
                "no result on this server matches that state handle",
                "repeat the original request to start a fresh result",
            ));
        };
        if now_seconds > stored.expires_at {
            self.results.remove(handle);
            return Err(PageError::new(
                PageErrorKind::StateHandleExpired,
                format!(
                    "the state handle expired after {} seconds",
                    self.config.ttl_seconds
                ),
                "repeat the original request to page the result again",
            ));
        }
        let total = stored.response.facts.len();
        let Some(offset) =
            parse_cursor(handle, cursor).filter(|offset| *offset > 0 && *offset < total)
        else {
            return Err(PageError::new(
                PageErrorKind::UnknownCursor,
                "the cursor does not name a page of this result",
                "continue with both the handle and the next_cursor the previous page returned",
            ));
        };
        slice(
            &stored.response,
            offset,
            stored.full_result_bytes,
            handle,
            self.usable(),
        )
    }

    fn usable(&self) -> usize {
        usable_payload_bytes(self.config.page_bytes)
    }
}

/// The largest prefix of the remaining facts whose page fits the usable body.
fn slice(
    full: &ToolResponse,
    offset: usize,
    full_result_bytes: usize,
    handle: &str,
    usable: usize,
) -> Result<ToolResponse, PageError> {
    let remaining = full.facts.len() - offset;
    let mut low = 0;
    let mut high = remaining.min(PAGE_MAX_FACTS);
    while low < high {
        let mid = low + (high - low).div_ceil(2);
        let candidate = page(full, offset, mid, full_result_bytes, Some(handle));
        if serialized_len(&candidate) <= usable {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    if low == 0 {
        return Err(indivisible_fact(usable));
    }
    Ok(page(full, offset, low, full_result_bytes, Some(handle)))
}

/// One page carrying `count` facts from `offset`; a `None` handle means the result is one page.
fn page(
    full: &ToolResponse,
    offset: usize,
    count: usize,
    full_result_bytes: usize,
    handle: Option<&str>,
) -> ToolResponse {
    let total = full.facts.len();
    let complete = offset + count >= total;
    ToolResponse {
        status: full.status,
        facts: full.facts[offset..offset + count].to_vec(),
        citations: full.citations.clone(),
        path: full.path.clone(),
        ontology_terms: full.ontology_terms.clone(),
        completeness: Completeness {
            returned: count,
            offset,
            total_matches: total,
            remaining: total - offset - count,
            complete,
            handle: handle.map(str::to_owned),
            next_cursor: if complete {
                None
            } else {
                handle.map(|handle| cursor_for(handle, offset + count))
            },
            full_result_bytes: handle.map(|_| full_result_bytes.to_string()),
            note: handle.map(|_| if complete { FINAL_NOTE } else { PARTIAL_NOTE }.to_owned()),
        },
    }
}

fn serialized_len(response: &ToolResponse) -> usize {
    serde_json::to_vec(response)
        .expect("the tool result serializes")
        .len()
}

fn mint_handle() -> String {
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).expect("the OS CSPRNG is available");
    random.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Constant width, so a page's measured size does not depend on which cursor it carries.
fn cursor_for(handle: &str, offset: usize) -> String {
    format!("{handle}.{offset:012}")
}

fn parse_cursor(handle: &str, cursor: &str) -> Option<usize> {
    cursor.strip_prefix(handle)?.strip_prefix('.')?.parse().ok()
}

fn indivisible_fact(usable: usize) -> PageError {
    PageError::new(
        PageErrorKind::OverCap,
        format!("one fact is larger than the {usable} byte usable page body"),
        "narrow the request or use shorter text so one fact fits, or raise the page size",
    )
}

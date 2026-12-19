// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! Size discipline (service spec §3.3–§3.4, ticket #48): a declared page cap with an envelope
//! reserve, an explicit server-minted state handle plus opaque cursor that expires at the
//! configured TTL, and refusal instead of truncation.
//!
//! A page is measured as the carried `tools/call` result the transport emits (#84): the
//! envelope plus its `content` text block and `structuredContent` copies. The JSON-RPC frame on
//! top is what the reserve pays for. The store keeps the full results it minted handles for — plus
//! their cursors — and nothing else: no session, no implicit state, and a handle is useless without
//! its cursor or on another server.

use crate::response::{Citation, Completeness, ENVELOPE_RESERVE_BYTES, ToolResponse};
use crate::transport::{carried_value, usable_payload_bytes};
use std::collections::HashMap;
use std::fmt;

/// The note every page of a multi-page result carries, so a partial answer is never presented
/// as the whole (§3.3).
const PARTIAL_NOTE: &str =
    "partial result: continue with this handle and next_cursor, or narrow the request";
/// The last page of a paged result: it closes the result but came from a state handle.
const FINAL_NOTE: &str = "final page of a paged result: every fact has now been returned";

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
    /// `first` was handed a result that is already a fragment.
    AlreadyPartial,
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

/// Which ordered vector a result pages: `query` rows live in `facts`, a `trace` path in `path`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Span {
    Facts,
    Path,
}

struct StoredResult {
    /// The complete result, with its facts/path in order.
    response: ToolResponse,
    /// The complete result's carried wire size, published on every page.
    full_result_bytes: usize,
    expires_at: u64,
    span: Span,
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

    /// Page 1 of one complete result. Mints a handle only when it does not fit one page.
    pub fn first(
        &mut self,
        response: ToolResponse,
        now_seconds: u64,
    ) -> Result<ToolResponse, PageError> {
        // A result with no facts and a path is `trace`'s path result; paging it as facts would
        // return a complete page with nothing on it.
        let span = if response.facts.is_empty() && !response.path.is_empty() {
            Span::Path
        } else {
            Span::Facts
        };
        self.first_span(response, now_seconds, span)
    }

    /// Page 1 of one complete path result: `path` and its parallel `citations` page together.
    pub fn first_path(
        &mut self,
        response: ToolResponse,
        now_seconds: u64,
    ) -> Result<ToolResponse, PageError> {
        self.first_span(response, now_seconds, Span::Path)
    }

    /// Pass through a result that has no pageable span (an `explain` by IRI) only when it fits a
    /// page. A single oversized explanation is refused with a narrowing hint, never sent whole
    /// (§3.4, #75).
    pub fn single_frame(&self, response: ToolResponse) -> Result<ToolResponse, PageError> {
        let usable = self.page_capacity()?;
        let carried = carried_len(&response);
        if carried > usable {
            return Err(PageError::new(
                PageErrorKind::OverCap,
                format!(
                    "the explanation's carried result of {carried} bytes exceeds the {} byte page cap",
                    self.config.page_bytes
                ),
                "narrow the request: explain one assertion at a time",
            ));
        }
        Ok(response)
    }

    fn page_capacity(&self) -> Result<usize, PageError> {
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
        Ok(usable)
    }

    fn first_span(
        &mut self,
        response: ToolResponse,
        now_seconds: u64,
        span: Span,
    ) -> Result<ToolResponse, PageError> {
        // Reclaim results whose handle was never followed after expiry.
        self.results
            .retain(|_, stored| stored.expires_at >= now_seconds);
        if response.completeness.is_partial() {
            return Err(PageError::new(
                PageErrorKind::AlreadyPartial,
                "the result handed to `first` is already partial: paging it would present a fragment as the whole",
                "pass the complete result; a partial result already carries its handle and cursor",
            ));
        }

        let usable = self.page_capacity()?;
        let total = span_len(&response, span);
        let full_result_bytes = carried_len(&response);
        let complete = page(&response, 0, total, full_result_bytes, None, span);
        if carried_len(&complete) <= usable {
            return Ok(complete);
        }

        let handle = mint_handle();
        // Refuse up front: an entry that cannot fit a page on its own would be truncated later.
        for offset in 0..total {
            let alone = page(&response, offset, 1, full_result_bytes, Some(&handle), span);
            if carried_len(&alone) > usable {
                return Err(indivisible_fact(usable));
            }
        }

        let first = slice(&response, 0, full_result_bytes, &handle, usable, span)?;
        self.results.insert(
            handle,
            StoredResult {
                response,
                full_result_bytes,
                expires_at: now_seconds.saturating_add(self.config.ttl_seconds),
                span,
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
        let total = span_len(&stored.response, stored.span);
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
            stored.span,
        )
    }

    fn usable(&self) -> usize {
        usable_payload_bytes(self.config.page_bytes)
    }
}

/// The number of entries the result pages, in the order they arrived.
fn span_len(response: &ToolResponse, span: Span) -> usize {
    match span {
        Span::Facts => response.facts.len(),
        Span::Path => response.path.len(),
    }
}

/// The largest prefix of the remaining entries whose page fits the usable body.
fn slice(
    full: &ToolResponse,
    offset: usize,
    full_result_bytes: usize,
    handle: &str,
    usable: usize,
    span: Span,
) -> Result<ToolResponse, PageError> {
    let remaining = span_len(full, span) - offset;
    let mut low = 0;
    let mut high = remaining;
    while low < high {
        let mid = low + (high - low).div_ceil(2);
        let candidate = page(full, offset, mid, full_result_bytes, Some(handle), span);
        if carried_len(&candidate) <= usable {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    if low == 0 {
        return Err(indivisible_fact(usable));
    }
    Ok(page(
        full,
        offset,
        low,
        full_result_bytes,
        Some(handle),
        span,
    ))
}

/// One page carrying `count` entries from `offset`; a `None` handle means the result is one page.
fn page(
    full: &ToolResponse,
    offset: usize,
    count: usize,
    full_result_bytes: usize,
    handle: Option<&str>,
    span: Span,
) -> ToolResponse {
    let total = span_len(full, span);
    let complete = offset + count >= total;
    let (facts, path, citations) = match span {
        Span::Facts => (
            full.facts[offset..offset + count].to_vec(),
            // Only the span is scoped; the off-span vector passes through as the producer
            // supplied it.
            full.path.clone(),
            citations_for(&full.citations, full.facts.len(), offset, count),
        ),
        Span::Path => (
            full.facts.clone(),
            full.path[offset..offset + count].to_vec(),
            citations_for(&full.citations, full.path.len(), offset, count),
        ),
    };
    ToolResponse {
        // #55: a pinned result keeps reporting its pin on every page it produces.
        meta: full.meta.clone(),
        status: full.status,
        facts,
        citations,
        path,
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
            // An unpaged result keeps its own note (`no_path` names its gap); a paged one marks
            // itself partial.
            note: handle.map_or_else(
                || full.completeness.note.clone(),
                |_| Some(if complete { FINAL_NOTE } else { PARTIAL_NOTE }.to_owned()),
            ),
        },
    }
}

/// The citations of the entries this page returns, when they are parallel to the span.
///
/// A non-parallel array is kept whole. That shape is settled, not pending: `describe` emits one
/// fact per instance while its citations split per `(graph, extractionTrust)` (ADR-0005 item 5),
/// so the citations are deliberately not parallel to the facts and stay whole when paged.
fn citations_for(
    citations: &[Citation],
    entries: usize,
    offset: usize,
    count: usize,
) -> Vec<Citation> {
    if citations.len() == entries {
        citations[offset..offset + count].to_vec()
    } else {
        citations.to_vec()
    }
}

fn carried_len(response: &ToolResponse) -> usize {
    serde_json::to_vec(&carried_value(response))
        .expect("the carried tool result serializes")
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::response::{ExtractionTrust, Fact, Status};

    /// `facts` facts of a `total_matches` result starting at `offset`.
    fn response(facts: usize, total_matches: usize, offset: usize) -> ToolResponse {
        let facts: Vec<Fact> = (0..facts)
            .map(|index| Fact {
                text: format!("fact {index:05}"),
                extraction_trust: ExtractionTrust::Curated,
            })
            .collect();
        let remaining = total_matches - offset - facts.len();
        ToolResponse {
            meta: None,
            status: Status::Ok,
            completeness: Completeness {
                returned: facts.len(),
                offset,
                total_matches,
                remaining,
                complete: remaining == 0,
                handle: None,
                next_cursor: None,
                full_result_bytes: None,
                note: None,
            },
            facts,
            citations: Vec::new(),
            path: Vec::new(),
            ontology_terms: Vec::new(),
        }
    }

    #[test]
    fn first_evicts_expired_results_even_when_they_are_never_followed() {
        let mut store = PageStore::new(PageConfig {
            page_bytes: 8 * 1024,
            ttl_seconds: 30,
        });
        store
            .first(response(200, 200, 0), 1_000)
            .expect("200 facts do not fit 4 KiB, so a handle is minted");
        assert_eq!(store.results.len(), 1);

        store
            .first(response(200, 200, 0), 1_031)
            .expect("the second result mints its own handle");
        assert_eq!(
            store.results.len(),
            1,
            "the first handle expired and was reclaimed without being followed"
        );
    }

    #[test]
    fn first_refuses_an_already_partial_response() {
        let mut store = PageStore::new(PageConfig {
            page_bytes: 8 * 1024,
            ttl_seconds: 30,
        });
        let error = store
            .first(response(1, 2, 0), 1_000)
            .expect_err("a fragment must not be re-labelled as the whole result");
        assert_eq!(error.kind(), PageErrorKind::AlreadyPartial);
    }
}

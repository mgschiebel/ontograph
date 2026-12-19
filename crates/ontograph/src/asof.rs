// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! `as_of`: a pinned read (service spec §4.2, ticket #55).
//!
//! A pin is a commit version. A version pins the whole dataset, so an attach-set read at N sees
//! every attached graph at N; validity is evaluated at that commit's time, never at "now", so
//! commit N+1 is invisible. An RFC3339 instant resolves to the greatest commit at or before it.
//! A time before the first commit is `no_results`; a version the store does not have is refused.
//! The install is itself a pinnable commit: the pack-load activity records its version.

use crate::query::{QueryError, QueryErrorKind, store_error};
use crate::store::Store;
use crate::transform;

/// A resolved pin: the version and the instant validity is read at.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Pin {
    pub version: u64,
    /// The resolved commit's own record time (`prov:startedAtTime` of the activity that recorded
    /// the version), never the request.
    #[serde(rename = "committed_at")]
    pub committed_at: String,
    /// The instant validity was read at: the commit's time for a version pin, the requested
    /// instant for a time pin.
    pub validity_at: String,
}

/// Resolve one pin request. `None` is "nothing had been committed yet" (`no_results`).
///
/// # Errors
/// A version the store does not have, a malformed instant, or a store failure.
pub fn resolve(
    store: &dyn Store,
    version: Option<u64>,
    at: Option<&str>,
) -> Result<Option<Pin>, QueryError> {
    match (version, at) {
        (Some(version), None) => {
            let head = store.commit_version().map_err(store_error)?;
            if version == 0 || version > head {
                return Err(QueryError::new(
                    QueryErrorKind::Unsupported,
                    format!("version {version} is not a commit in this store"),
                    Some(if head == 0 {
                        "the store has no commit yet".to_owned()
                    } else {
                        format!("use a version between 1 and {head}")
                    }),
                ));
            }
            let committed_at = commit_time(store, version)?;
            Ok(Some(Pin {
                version,
                validity_at: committed_at.clone(),
                committed_at,
            }))
        }
        (None, Some(at)) => {
            // Instants compare in a canonical fixed-width form; an offset would sort wrongly.
            if !is_utc_rfc3339(at) {
                return Err(QueryError::new(
                    QueryErrorKind::Unsupported,
                    format!("{at:?} is not an RFC3339 UTC instant"),
                    Some("write the instant as YYYY-MM-DDTHH:MM:SS(.fff)Z".into()),
                ));
            }
            let Some(version) = transform::version_at(store, at)
                .map_err(|error| QueryError::new(QueryErrorKind::Store, error.to_string(), None))?
            else {
                return Ok(None);
            };
            Ok(Some(Pin {
                version,
                committed_at: commit_time(store, version)?,
                validity_at: at.to_owned(),
            }))
        }
        (Some(_), Some(_)) => Err(QueryError::new(
            QueryErrorKind::Unsupported,
            "as_of takes either `version` or `at`, not both",
            Some("pin one: a commit version or an RFC3339 instant".into()),
        )),
        (None, None) => Err(QueryError::new(
            QueryErrorKind::Unsupported,
            "as_of needs a pin",
            Some("pass `version` (a commit number) or `at` (an RFC3339 UTC instant)".into()),
        )),
    }
}

/// The resolved commit's record time.
fn commit_time(store: &dyn Store, version: u64) -> Result<String, QueryError> {
    let committed_at = transform::commit_time_at_version(store, version)
        .map_err(|error| QueryError::new(QueryErrorKind::Store, error.to_string(), None))?;
    committed_at.ok_or_else(|| {
        QueryError::new(
            QueryErrorKind::Store,
            format!("commit {version} records no provenance time"),
            None,
        )
    })
}

/// Days in a Gregorian month, so `2026-02-31` is not a date.
fn days_in_month(year: u32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year.is_multiple_of(4) && !year.is_multiple_of(100) || year.is_multiple_of(400) => 29,
        2 => 28,
        _ => 0,
    }
}

/// `YYYY-MM-DDTHH:MM:SS` with an optional fractional part and exactly one trailing UTC `Z`, with
/// in-range fields. An offset is not accepted: instants compare in a canonical fixed-width form.
pub(crate) fn is_utc_rfc3339(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.len() < 20 {
        return false;
    }
    let digits = |range: std::ops::Range<usize>| {
        text.get(range)
            .is_some_and(|slice| slice.bytes().all(|byte| byte.is_ascii_digit()))
    };
    let number =
        |range: std::ops::Range<usize>| text.get(range).and_then(|slice| slice.parse::<u32>().ok());
    let year = number(0..4).unwrap_or(0);
    let month = number(5..7).unwrap_or(0);
    let day = number(8..10).unwrap_or(0);
    let date_ok = digits(0..4)
        && bytes[4] == b'-'
        && (1..=12).contains(&month)
        && bytes[7] == b'-'
        && day >= 1
        && day <= days_in_month(year, month);
    let time_ok = bytes[10] == b'T'
        && digits(11..13)
        && (0..=23).contains(&number(11..13).unwrap_or(99))
        && bytes[13] == b':'
        && digits(14..16)
        && (0..=59).contains(&number(14..16).unwrap_or(99))
        && bytes[16] == b':'
        && digits(17..19)
        // RFC3339 permits a leap second only at 23:59:60.
        && (number(17..19).unwrap_or(99) < 60
            || (number(17..19) == Some(60)
                && number(11..13) == Some(23)
                && number(14..16) == Some(59)));
    if !(date_ok && time_ok) {
        return false;
    }
    if bytes[19] == b'Z' {
        return bytes.len() == 20;
    }
    if bytes[19] != b'.' || !text.ends_with('Z') {
        return false;
    }
    let fraction = &bytes[20..bytes.len() - 1];
    !fraction.is_empty() && fraction.len() <= 9 && fraction.iter().all(|byte| byte.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utc_instants_are_accepted_and_anything_else_is_not() {
        for good in [
            "2026-12-14T10:00:00Z",
            "2026-12-14T10:00:00.000Z",
            "2026-12-14T10:00:00.123456Z",
            "2026-12-31T23:59:60Z",
        ] {
            assert!(is_utc_rfc3339(good), "{good}");
        }
        for bad in [
            "2026-12-14T10:00:00+01:00",
            "2026-12-14T10:00:00.000+01:00Z",
            "2026-12-14T10:00:00ZZ",
            "2026-12-14T10:00:00.Z",
            "2026-12-14T10:00:00.1234567890Z",
            "2026-12-14T24:00:00Z",
            "2026-12-14T10:60:00Z",
            "2026-12-14T10:00:60Z",
            "2026-13-01T00:00:00Z",
            "2026-12-32T00:00:00Z",
            "2026-02-31T00:00:00Z",
            "2025-02-29T00:00:00Z",
            "2026-12-14 10:00:00Z",
            "2026-12-14T10:00Z",
            "not a time",
            "",
        ] {
            assert!(!is_utc_rfc3339(bad), "{bad}");
        }
    }
}

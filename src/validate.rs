//! Checks for the documented limits, run before a request is sent.

use std::ops::RangeInclusive;

use crate::error::{Error, Result};

/// Length in UTF-16 code units: the API counts an emoji as two characters.
pub(crate) fn len_utf16(s: &str) -> usize {
    s.encode_utf16().count()
}

pub(crate) fn required(field: &str, value: &str) -> Result<()> {
    if value.trim().is_empty() {
        return Err(Error::validation(field, "must not be empty"));
    }
    Ok(())
}

pub(crate) fn max_len(field: &str, value: &str, max: usize) -> Result<()> {
    let n = len_utf16(value);
    if n > max {
        return Err(Error::validation(
            field,
            format!("is {n} characters, maximum is {max}"),
        ));
    }
    Ok(())
}

pub(crate) fn range(field: &str, value: Option<u32>, range: RangeInclusive<u32>) -> Result<()> {
    match value {
        Some(v) if !range.contains(&v) => Err(Error::validation(
            field,
            format!("is {v}, must be {} to {}", range.start(), range.end()),
        )),
        _ => Ok(()),
    }
}

/// An id that goes into the URL path: a UUID or a campaign code such as
/// `CMP-000002`. The character set also keeps a caller's input from changing
/// which endpoint is called.
pub(crate) fn path_id(field: &str, value: &str) -> Result<()> {
    required(field, value)?;
    let ok = |b: u8| b.is_ascii_alphanumeric() || b == b'-' || b == b'_';
    if !value.bytes().all(ok) {
        return Err(Error::validation(
            field,
            "must contain only letters, digits, '-' and '_'",
        ));
    }
    Ok(())
}

pub(crate) fn idempotency_key(value: &str) -> Result<()> {
    const FIELD: &str = "Idempotency-Key";
    required(FIELD, value)?;
    max_len(FIELD, value, crate::messages::MAX_IDEMPOTENCY_KEY_LEN)?;
    // Servers drop spaces around a header value, which would make two
    // different keys equal.
    if !value.bytes().all(|b| (b' '..=b'~').contains(&b)) || value.trim() != value {
        return Err(Error::validation(
            FIELD,
            "must be printable ASCII without spaces at either end",
        ));
    }
    Ok(())
}

/// Whether `s` still has a `{{…}}` placeholder.
pub(crate) fn has_placeholder(s: &str) -> bool {
    s.split_once("{{")
        .is_some_and(|(_, rest)| rest.contains("}}"))
}

//! Cursor pagination.

use serde::Deserialize;

/// One page of a cursor-paginated list.
///
/// While [`next_cursor`](Page::next_cursor) is `Some`, repeat the call with the
/// same filters and that cursor to get the next page.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct Page<T> {
    /// Items on this page.
    pub data: Vec<T>,
    /// Cursor for the next page, `None` on the last one.
    pub next_cursor: Option<String>,
}

impl<T> Page<T> {
    /// Whether there is another page after this one.
    pub fn has_more(&self) -> bool {
        self.next_cursor.is_some()
    }
}

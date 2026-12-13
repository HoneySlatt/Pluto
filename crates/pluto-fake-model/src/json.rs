//! The one place that writes compact JSON, which the byte counts, the wire and the journal share.

use serde::Serialize;

/// The compact JSON of plain data (a `serde_json::Value`, the journal's entries).
#[expect(
    clippy::expect_used,
    reason = "every caller passes a `serde_json::Value` or a derived struct of strings, numbers and \
              options; serialising those to memory cannot fail"
)]
pub(crate) fn compact(value: &impl Serialize) -> String {
    serde_json::to_string(value).expect("plain data with string keys always serialises")
}

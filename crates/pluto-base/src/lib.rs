//! The new foundation's lowest crate, in its pure core layer
//! (docs/adr/0057-the-new-foundations-crates-in-five-checked-layers.md).
//!
//! It does no I/O and reads neither the clock nor a random source: what needs the time or random
//! bytes takes them as inputs (docs/adr/0058-tokio-at-the-edges-a-pure-core.md).
//! `scripts/dependency-direction.py` refuses anything else in its sources and its dependencies.
//!
//! - [`error`]: the stable code every error carries
//!   (docs/adr/0060-errors-with-stable-string-codes-and-diagnostics.md).
//! - [`id`]: typed identifiers in UUID v7 (docs/adr/0064-identifiers-uuid-v7.md).
//! - [`time`]: a moment, given by the caller (docs/adr/0058-tokio-at-the-edges-a-pure-core.md).
#![deny(missing_docs, unsafe_code, clippy::expect_used)]

pub mod error;
pub mod id;
pub mod time;

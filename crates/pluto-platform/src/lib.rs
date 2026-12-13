//! The new foundation's one platform boundary, in the edges layer
//! (docs/adr/0057-the-new-foundations-crates-in-five-checked-layers.md): what differs between
//! Linux, macOS and Windows lives here, so that the crates above never ask which system they run on.
//!
//! - [`folders`]: Pluto's four roots on each system, or under `PLUTO_HOME`
//!   (docs/adr/0063-plutos-name-and-its-data-folders.md).
//! - [`layout`]: the data root's layout version, the corpus's first format.
//! - [`durable`]: the one way to write a whole file, and [`lock`], the one writer's lock
//!   (docs/adr/0066-the-durable-write-and-the-one-writer-lock.md).
//!
//! Everything here is portable and tested on the three systems in CI
//! (docs/adr/0044-five-platforms-at-going-public.md).
#![deny(missing_docs, unsafe_code, clippy::expect_used)]

pub mod durable;
pub mod folders;
pub mod layout;
pub mod lock;

/// The application's name, from which its folders' names come. It appears in no persisted format
/// and no protocol message, so that a rename stays a move of folders
/// (docs/adr/0063-plutos-name-and-its-data-folders.md).
pub const NAME: &str = "Pluto";

/// The application's identifier, which names its folders on macOS, and later its Flatpak and its
/// D-Bus names.
pub const APPLICATION_ID: &str = "io.github.HoneySlatt.Pluto";

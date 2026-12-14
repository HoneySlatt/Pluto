//! The new foundation's one platform boundary, in the edges layer
//! (docs/adr/0057-the-new-foundations-crates-in-five-checked-layers.md): what differs between
//! Linux, macOS and Windows lives here, so that the crates above never ask which system they run on.
//!
//! - [`folders`]: Pluto's four roots on each system, or under `PLUTO_HOME`
//!   (docs/adr/0063-plutos-name-and-its-data-folders.md); [`create_folder_durably`] for the
//!   folders inside them.
//! - [`layout`]: the data root's layout version, the corpus's first format.
//! - [`durable`]: the one way to write a whole file, [`append`] the log's append, and [`lock`],
//!   the one writer's lock (docs/adr/0066-the-durable-write-and-the-one-writer-lock.md).
//!
//! Everything here is portable and tested on the three systems in CI
//! (docs/adr/0044-five-platforms-at-going-public.md).
#![deny(missing_docs, unsafe_code, clippy::expect_used)]

pub mod append;
pub mod durable;
pub mod folders;
pub mod layout;
pub mod lock;

use std::io;
use std::path::Path;

/// The application's name, from which its folders' names come. It appears in no persisted format
/// and no protocol message, so that a rename stays a move of folders
/// (docs/adr/0063-plutos-name-and-its-data-folders.md).
pub const NAME: &str = "Pluto";

/// The application's identifier, which names its folders on macOS, and later its Flatpak and its
/// D-Bus names.
pub const APPLICATION_ID: &str = "io.github.HoneySlatt.Pluto";

/// Creates the folder at `path` and its missing parents, readable by the owner alone on Unix (mode
/// 0700, as [`folders::Roots::create`] makes the roots), and makes each new folder's entry durable:
/// on Unix the folder that holds it is synced, so that a power loss cannot take back a folder
/// whose files were then written durably. Windows has no folder sync ([`durable`]'s limits).
/// Folders that exist are left as they are.
pub fn create_folder_durably(path: &Path) -> io::Result<()> {
    let mut missing = Vec::new();
    let mut ancestor = path;
    while !ancestor.as_os_str().is_empty() && !ancestor.is_dir() {
        missing.push(ancestor);
        match ancestor.parent() {
            Some(parent) => ancestor = parent,
            None => break,
        }
    }
    for folder in missing.into_iter().rev() {
        folders::create_private_folder(folder)?;
        if let Some(parent) = folder
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            durable::sync_folder(parent)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::durable::tests::scratch;

    #[test]
    fn create_folder_durably_makes_every_missing_folder_private_and_leaves_existing_ones() {
        let root = scratch("create-folder");
        let deep = root.join("a").join("b").join("c");
        create_folder_durably(&deep).unwrap();
        assert!(deep.is_dir());
        create_folder_durably(&deep).unwrap();
        #[cfg(unix)]
        for folder in [root.join("a"), root.join("a/b"), deep.clone()] {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&folder).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o700, "{}", folder.display());
        }
        let file = root.join("file");
        crate::durable::write_durably(&file, b"").unwrap();
        assert!(create_folder_durably(&file.join("below")).is_err());
    }
}

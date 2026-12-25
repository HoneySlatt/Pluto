//! Writing a whole file so that a crash or a power loss leaves either the old file or the new
//! one, never a mix or an empty file: the clients' settings, drafts and the like.

use std::fs::File;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

/// Replaces the file at `path` with `bytes`: written to a temporary file beside it, flushed to
/// the disk, renamed over the old one, then the folder's entry flushed too. The folder must
/// exist. On an error the old file is untouched and the temporary file removed.
pub fn write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let temporary = beside(path, ".tmp")?;
    let file = File::create(&temporary);
    replace(path, &temporary, file, bytes)
}

/// [`write`] in a folder that is not the program's own, where the owner chose to save something:
/// the temporary file takes a name that nothing there has.
pub fn save(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut number = 0;
    loop {
        let temporary = beside(path, &format!(".pluto-{number}.tmp"))?;
        match File::create_new(&temporary) {
            Err(error) if error.kind() == ErrorKind::AlreadyExists && number < 1000 => number += 1,
            // Nothing of it is there to remove.
            Err(error) => return Err(error),
            file => return replace(path, &temporary, file, bytes),
        }
    }
}

/// The file beside `path` whose name is its own with `ending` after it.
fn beside(path: &Path, ending: &str) -> std::io::Result<PathBuf> {
    let name = path
        .file_name()
        .ok_or_else(|| std::io::Error::other("the path names no file"))?;
    let mut name = name.to_os_string();
    name.push(ending);
    Ok(path.with_file_name(name))
}

/// Writes `bytes` in the file `temporary`, just created, then puts it in place of `path`.
fn replace(
    path: &Path,
    temporary: &Path,
    file: std::io::Result<File>,
    bytes: &[u8],
) -> std::io::Result<()> {
    let written = file.and_then(|mut file| {
        file.write_all(bytes)?;
        file.sync_all()
    });
    let replaced = written.and_then(|()| std::fs::rename(temporary, path));
    if let Err(error) = replaced {
        let _ = std::fs::remove_file(temporary);
        return Err(error);
    }
    // The rename is durable once the folder's entry is: on Linux, a folder opens read-only and
    // syncs like a file.
    let folder = path.parent().unwrap_or(Path::new("."));
    File::open(if folder.as_os_str().is_empty() {
        Path::new(".")
    } else {
        folder
    })?
    .sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder() -> std::path::PathBuf {
        let folder = std::env::temp_dir().join(format!("pluto-durable-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn a_file_is_written_then_replaced_whole() {
        let folder = folder();
        let path = folder.join("settings.json");
        write(&path, b"first").unwrap();
        write(&path, b"second, longer").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"second, longer");
        let names: Vec<_> = std::fs::read_dir(&folder).unwrap().collect();
        assert_eq!(names.len(), 1, "a temporary file stayed");
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Where the owner saves a file, all the others are theirs.
    #[test]
    fn a_saved_file_leaves_its_neighbours() {
        let folder = folder();
        let path = folder.join("report.txt");
        for name in ["report.txt.tmp", "report.txt.pluto-0.tmp"] {
            std::fs::write(folder.join(name), name).unwrap();
        }
        save(&path, b"first").unwrap();
        save(&path, b"second").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"second");
        for name in ["report.txt.tmp", "report.txt.pluto-0.tmp"] {
            let kept = std::fs::read_to_string(folder.join(name)).unwrap();
            assert_eq!(kept, name);
        }
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 3);
        // A folder is not replaced, and nothing is left beside it.
        std::fs::create_dir(folder.join("taken")).unwrap();
        assert!(save(&folder.join("taken"), b"x").is_err());
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 4);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_failed_write_leaves_the_old_file_and_no_temporary() {
        let folder = folder();
        let path = folder.join("settings.json");
        write(&path, b"kept").unwrap();
        // A folder where the temporary file would go makes its creation fail.
        std::fs::create_dir(folder.join("settings.json.tmp")).unwrap();
        assert!(write(&path, b"lost").is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"kept");
        assert!(write(&folder.join("missing/settings.json"), b"x").is_err());
        std::fs::remove_dir_all(folder).unwrap();
    }
}

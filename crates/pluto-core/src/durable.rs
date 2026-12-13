//! Writing a whole file so that a crash or a power loss leaves either the old file or the new
//! one, never a mix or an empty file: the clients' settings, drafts and the like.

use std::io::Write;
use std::path::Path;

/// Replaces the file at `path` with `bytes`: written to a temporary file beside it, flushed to
/// the disk, renamed over the old one, then the folder's entry flushed too. The folder must
/// exist. On an error the old file is untouched and the temporary file removed.
pub fn write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let name = path
        .file_name()
        .ok_or_else(|| std::io::Error::other("the path names no file"))?;
    let folder = path.parent().unwrap_or(Path::new("."));
    let mut temporary_name = name.to_os_string();
    temporary_name.push(".tmp");
    let temporary = folder.join(temporary_name);
    let written = std::fs::File::create(&temporary).and_then(|mut file| {
        file.write_all(bytes)?;
        file.sync_all()
    });
    let replaced = written.and_then(|()| std::fs::rename(&temporary, path));
    if let Err(error) = replaced {
        let _ = std::fs::remove_file(&temporary);
        return Err(error);
    }
    // The rename is durable once the folder's entry is: on Linux, a folder opens read-only and
    // syncs like a file.
    std::fs::File::open(if folder.as_os_str().is_empty() {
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

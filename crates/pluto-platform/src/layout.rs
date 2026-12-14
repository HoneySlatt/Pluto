//! The data root's layout version (docs/adr/0063-plutos-name-and-its-data-folders.md).
//!
//! The data root holds one small file, `layout`, whose one line names two versions of the folders'
//! arrangement: the one written, and the oldest it stays compatible with, `layout 2 compatible 1`
//! and a line feed (docs/adr/0071-the-data-layouts-compatibility.md). A Pluto that knows at least
//! the compatible version uses the root, so that a rollback after an additive change still works;
//! one older than that refuses it rather than misread it, and says to update. A root that holds
//! files but no `layout` is not Pluto's, or was damaged, and is refused too. The file is outside
//! input, read bounded, and fuzzed (`fuzz/`); each version Pluto ever wrote has its file in
//! `corpus/data-layout/`, which the tests read.
//!
//! Whoever opens the layout with [`open`] holds the data root's lock first, [`LOCK_NAME`] in the
//! root ([`crate::lock::Lock`]), so that two programs never write it at once, and stale temporaries
//! a killed first start left can be removed safely; [`open`] raises an older layout to this one.
//! A session's agent, which runs beside that holder, only reads it, with [`read`], and refuses a
//! root it cannot use (docs/adr/0076-the-session-logs-format.md).
//!
//! The versions:
//! - 1: the data root as M2.0c made it: this file, and the root's lock.
//! - 2, compatible with 1: [`SESSIONS`] added, one folder per session, made by the session's
//!   writer (docs/adr/0076-the-session-logs-format.md). An older Pluto leaves a folder it does not
//!   know alone, so it still uses the root.

use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use pluto_base::error::{ErrorClass, ErrorCode};

use crate::durable::write_durably;

/// The layout this Pluto writes: its version, and the oldest version that can still use a root it
/// wrote. A change raises `compatible` only when an older Pluto would misread or damage the root.
pub const CURRENT: Layout = Layout {
    version: 2,
    compatible: 1,
};

/// A data root's layout, as its file names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    /// The version that wrote the root.
    pub version: u32,
    /// The oldest version that can use it, at most `version`.
    pub compatible: u32,
}

/// The file's name, in the data root.
pub const FILE_NAME: &str = "layout";

/// The name of the data root's lock, in the data root: one program at a time uses a data root
/// (docs/adr/0063-plutos-name-and-its-data-folders.md).
pub const LOCK_NAME: &str = "lock";

/// The folder of the sessions, in the data root, since layout 2: `sessions/<session id>/`, not
/// sharded (docs/adr/0076-the-session-logs-format.md).
pub const SESSIONS: &str = "sessions";

/// The most bytes the file may hold: its one line, with room to spare.
const MAX_BYTES: u64 = 64;

/// The code of a layout newer than this Pluto knows.
pub const LAYOUT_NEWER: ErrorCode = ErrorCode::new(
    "platform-layout-newer",
    ErrorClass::PersonMustAct,
    "{path} holds layout {found}, which needs layout {compatible} at least; this Pluto knows {known}: update Pluto",
);

/// The code of a layout file that does not say a layout.
pub const LAYOUT_MALFORMED: ErrorCode = ErrorCode::new(
    "platform-layout-malformed",
    ErrorClass::PersonMustAct,
    "{path} does not name a layout: it holds {content}",
);

/// The code of a data root that holds files but no layout.
pub const LAYOUT_MISSING: ErrorCode = ErrorCode::new(
    "platform-layout-missing",
    ErrorClass::PersonMustAct,
    "{path} holds files but no layout file: it is not Pluto's data, or it was damaged",
);

/// The code of a layout file that could not be read or written.
pub const LAYOUT_FAILED: ErrorCode = ErrorCode::new(
    "platform-layout-failed",
    ErrorClass::Outside,
    "{path} could not be read or written: {reason}",
);

/// Why the data root's layout was refused.
#[derive(Debug)]
pub enum LayoutError {
    /// A layout whose compatible version is newer than [`CURRENT`]'s.
    Newer {
        /// The layout file.
        path: PathBuf,
        /// What it names.
        found: Layout,
    },
    /// A file that does not name a layout.
    Malformed {
        /// The layout file.
        path: PathBuf,
        /// What it holds, up to its first bytes.
        content: Vec<u8>,
    },
    /// A data root with files but no layout file.
    Missing {
        /// The data root.
        path: PathBuf,
    },
    /// The file or the root could not be read or written.
    Failed {
        /// The file or the root.
        path: PathBuf,
        /// The system's error.
        error: io::Error,
    },
}

impl LayoutError {
    /// The error's stable code.
    pub const fn code(&self) -> ErrorCode {
        match self {
            Self::Newer { .. } => LAYOUT_NEWER,
            Self::Malformed { .. } => LAYOUT_MALFORMED,
            Self::Missing { .. } => LAYOUT_MISSING,
            Self::Failed { .. } => LAYOUT_FAILED,
        }
    }
}

impl fmt::Display for LayoutError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Self::Newer { path, found } => LAYOUT_NEWER.render(&[
                ("path", &path.display()),
                ("found", &found.version),
                ("compatible", &found.compatible),
                ("known", &CURRENT.version),
            ]),
            Self::Malformed { path, content } => LAYOUT_MALFORMED.render(&[
                ("path", &path.display()),
                (
                    "content",
                    &format!("\"{}\"", String::from_utf8_lossy(content).escape_debug()),
                ),
            ]),
            Self::Missing { path } => LAYOUT_MISSING.render(&[("path", &path.display())]),
            Self::Failed { path, error } => {
                LAYOUT_FAILED.render(&[("path", &path.display()), ("reason", error)])
            }
        };
        formatter.write_str(&text)
    }
}

impl std::error::Error for LayoutError {}

/// The layout a file's bytes name, or `None` if they do not hold exactly
/// `layout <version> compatible <compatible>` and a line feed: decimal numbers from 1 without
/// leading zeros, the compatible one at most the version.
pub fn parse(bytes: &[u8]) -> Option<Layout> {
    let line = bytes.strip_prefix(b"layout ")?.strip_suffix(b"\n")?;
    let line = std::str::from_utf8(line).ok()?;
    let (version, compatible) = line.split_once(" compatible ")?;
    let (version, compatible) = (number(version)?, number(compatible)?);
    (compatible <= version).then_some(Layout {
        version,
        compatible,
    })
}

/// A decimal number from 1, written without a sign or leading zeros.
fn number(text: &str) -> Option<u32> {
    let well_formed = !text.is_empty()
        && !text.starts_with('0')
        && text.bytes().all(|byte| byte.is_ascii_digit());
    if well_formed { text.parse().ok() } else { None }
}

/// The bytes of the layout file for `layout`.
pub fn encode(layout: Layout) -> Vec<u8> {
    format!(
        "layout {} compatible {}\n",
        layout.version, layout.compatible
    )
    .into_bytes()
}

/// The data root's layout version, after checking that this Pluto can use it, the root's lock held
/// ([`LOCK_NAME`]). A new data root, holding nothing but its lock and the stale temporaries of a
/// first start that was killed, which are removed, gets the current layout, written durably; the
/// root must exist. An older layout this Pluto can use is raised to [`CURRENT`], durably; a newer
/// one it can use is left as it is.
pub fn open(data_root: &Path) -> Result<Layout, LayoutError> {
    let path = data_root.join(FILE_NAME);
    let failed = |path: &Path, error| LayoutError::Failed {
        path: path.to_owned(),
        error,
    };
    let Some(bytes) = read_file(&path)? else {
        let entries = fs::read_dir(data_root).map_err(|error| failed(data_root, error))?;
        let mut stale_temporaries = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|error| failed(data_root, error))?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with(".layout.") && name.ends_with(".tmp") {
                stale_temporaries.push(entry.path());
            } else if name != LOCK_NAME && name != format!("{LOCK_NAME}.holder") {
                return Err(LayoutError::Missing {
                    path: data_root.to_owned(),
                });
            }
        }
        for temporary in stale_temporaries {
            fs::remove_file(&temporary).map_err(|error| failed(&temporary, error))?;
        }
        write_durably(&path, &encode(CURRENT)).map_err(|error| failed(&path, error.error))?;
        return Ok(CURRENT);
    };
    let found = usable(path.clone(), bytes)?;
    if found.version < CURRENT.version {
        write_durably(&path, &encode(CURRENT)).map_err(|error| failed(&path, error.error))?;
        return Ok(CURRENT);
    }
    Ok(found)
}

/// The data root's layout version, read without the root's lock, after checking that this Pluto
/// can use it: what a session's agent runs, beside the lock's holder, who alone writes the file. A
/// root without the file is refused, as a file that cannot be read: only its holder makes it.
pub fn read(data_root: &Path) -> Result<Layout, LayoutError> {
    let path = data_root.join(FILE_NAME);
    match read_file(&path)? {
        Some(bytes) => usable(path, bytes),
        None => Err(LayoutError::Failed {
            path,
            error: io::Error::from(io::ErrorKind::NotFound),
        }),
    }
}

/// The layout file's bytes, read bounded, or `None` when it does not exist.
fn read_file(path: &Path) -> Result<Option<Vec<u8>>, LayoutError> {
    let mut bytes = Vec::new();
    match File::open(path).and_then(|file| file.take(MAX_BYTES + 1).read_to_end(&mut bytes)) {
        Ok(_) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(LayoutError::Failed {
            path: path.to_owned(),
            error,
        }),
    }
}

/// The layout `bytes` name, if this Pluto can use it.
fn usable(path: PathBuf, mut bytes: Vec<u8>) -> Result<Layout, LayoutError> {
    match parse(&bytes) {
        Some(found) if found.compatible > CURRENT.version => {
            Err(LayoutError::Newer { path, found })
        }
        Some(layout) => Ok(layout),
        None => {
            bytes.truncate(MAX_BYTES as usize);
            Err(LayoutError::Malformed {
                path,
                content: bytes,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::durable::tests::scratch;
    use std::time::Duration;

    const fn layout(version: u32, compatible: u32) -> Layout {
        Layout {
            version,
            compatible,
        }
    }

    #[test]
    fn parse_reads_only_the_exact_line() {
        assert_eq!(parse(b"layout 1 compatible 1\n"), Some(layout(1, 1)));
        assert_eq!(parse(b"layout 7 compatible 3\n"), Some(layout(7, 3)));
        assert_eq!(
            parse(b"layout 4294967295 compatible 4294967295\n"),
            Some(layout(u32::MAX, u32::MAX))
        );
        for refused in [
            &b""[..],
            b"layout 1\n",
            b"layout 1 compatible 1",
            b"layout 1 compatible 1\r\n",
            b"layout 01 compatible 1\n",
            b"layout 1 compatible 01\n",
            b"layout 0 compatible 0\n",
            b"layout -1 compatible 1\n",
            b"layout +1 compatible 1\n",
            b"layout  1 compatible 1\n",
            b"layout 1  compatible 1\n",
            b"Layout 1 compatible 1\n",
            b"layout 1 compatible 1\n\n",
            b"layout 1 compatible 2\n",
            b"layout 4294967296 compatible 1\n",
            b"layout 2 compatible 1 compatible 1\n",
            b"layout  compatible \n",
        ] {
            assert_eq!(
                parse(refused),
                None,
                "{:?}",
                String::from_utf8_lossy(refused)
            );
        }
        assert_eq!(parse(&encode(CURRENT)), Some(CURRENT));
    }

    #[test]
    fn a_newer_layout_compatible_with_this_one_is_used() {
        let root = scratch("layout-compatible");
        let newer = layout(CURRENT.version + 1, CURRENT.version);
        write_durably(&root.join(FILE_NAME), &encode(newer)).unwrap();
        assert_eq!(open(&root).unwrap(), newer);
    }

    #[test]
    fn a_new_root_gets_the_current_layout_and_reads_it_back() {
        let root = scratch("layout-new");
        assert_eq!(open(&root).unwrap(), CURRENT);
        assert_eq!(fs::read(root.join(FILE_NAME)).unwrap(), encode(CURRENT));
        assert_eq!(open(&root).unwrap(), CURRENT);
    }

    #[test]
    fn a_root_holding_its_lock_and_a_killed_starts_temporary_is_new() {
        let root = scratch("layout-locked");
        let _lock = crate::lock::Lock::acquire(&root.join(LOCK_NAME), Duration::ZERO).unwrap();
        write_durably(&root.join(".layout.4242-0.tmp"), b"layout").unwrap();
        assert_eq!(open(&root).unwrap(), CURRENT);
        let mut names: Vec<_> = fs::read_dir(&root)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(names, ["layout", "lock", "lock.holder"]);
    }

    #[test]
    fn a_root_with_files_but_no_layout_is_refused() {
        let root = scratch("layout-missing");
        write_durably(&root.join("something"), b"").unwrap();
        let error = open(&root).unwrap_err();
        assert_eq!(error.code().name(), "platform-layout-missing");
    }

    #[test]
    fn a_newer_or_malformed_layout_is_refused() {
        let root = scratch("layout-refused");
        let incompatible = layout(CURRENT.version + 1, CURRENT.version + 1);
        write_durably(&root.join(FILE_NAME), &encode(incompatible)).unwrap();
        let error = open(&root).unwrap_err();
        assert_eq!(error.code().name(), "platform-layout-newer");
        assert!(error.to_string().contains("update Pluto"), "{error}");
        write_durably(&root.join(FILE_NAME), &[b'x'; 4096]).unwrap();
        let error = open(&root).unwrap_err();
        assert_eq!(error.code().name(), "platform-layout-malformed");
        assert!(
            error.to_string().len() < 300,
            "a malformed file is shown cut: {error}"
        );
    }

    #[test]
    fn a_layout_1_root_is_raised_to_2_by_the_locks_holder_and_read_without_the_lock() {
        let root = scratch("layout-raise");
        let corpus = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus/data-layout");
        let layout_1 = fs::read(corpus.join("1").join(FILE_NAME)).unwrap();
        write_durably(&root.join(FILE_NAME), &layout_1).unwrap();
        assert_eq!(
            read(&root).unwrap(),
            layout(1, 1),
            "an agent reads a root as it is"
        );

        let holder = crate::lock::Lock::acquire(&root.join(LOCK_NAME), Duration::ZERO).unwrap();
        assert_eq!(open(&root).unwrap(), layout(2, 1));
        assert_eq!(
            fs::read(root.join(FILE_NAME)).unwrap(),
            fs::read(corpus.join("2").join(FILE_NAME)).unwrap(),
            "raised to layout 2, as the corpus holds it"
        );
        // The holder still holds the root's lock: an agent reads beside it, without the lock.
        assert_eq!(read(&root).unwrap(), CURRENT);
        drop(holder);
        assert_eq!(open(&root).unwrap(), CURRENT, "raised once");
    }

    #[test]
    fn read_refuses_a_root_this_pluto_cannot_use_and_never_writes() {
        let root = scratch("layout-read");
        let error = read(&root).unwrap_err();
        assert_eq!(error.code().name(), "platform-layout-failed");
        assert!(
            !root.join(FILE_NAME).exists(),
            "only the lock's holder writes the file"
        );

        let compatible = layout(CURRENT.version + 1, CURRENT.version);
        write_durably(&root.join(FILE_NAME), &encode(compatible)).unwrap();
        assert_eq!(read(&root).unwrap(), compatible);

        let incompatible = layout(CURRENT.version + 1, CURRENT.version + 1);
        write_durably(&root.join(FILE_NAME), &encode(incompatible)).unwrap();
        let error = read(&root).unwrap_err();
        assert_eq!(error.code().name(), "platform-layout-newer");
        assert!(error.to_string().contains("update Pluto"), "{error}");

        write_durably(&root.join(FILE_NAME), b"layout two\n").unwrap();
        assert_eq!(
            read(&root).unwrap_err().code().name(),
            "platform-layout-malformed"
        );
    }

    /// The corpus (docs/adr/0048-fuzzing-with-cargo-fuzz-replayed-as-tests.md): every version Pluto
    /// ever wrote has its file in `corpus/data-layout/<version>/`, and this Pluto reads each.
    #[test]
    fn every_version_in_the_corpus_is_read() {
        let corpus = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus/data-layout");
        let mut found = Vec::new();
        for entry in fs::read_dir(&corpus).unwrap() {
            let entry = entry.unwrap();
            let version: u32 = entry.file_name().to_str().unwrap().parse().unwrap();
            let bytes = fs::read(entry.path().join(FILE_NAME)).unwrap();
            let read = parse(&bytes).unwrap();
            assert_eq!(read.version, version, "{}", entry.path().display());
            found.push(version);
        }
        found.sort_unstable();
        assert_eq!(
            found,
            (1..=CURRENT.version).collect::<Vec<_>>(),
            "each version has its file in the corpus"
        );
    }
}

//! The data root's layout version (docs/adr/0063-plutos-name-and-its-data-folders.md).
//!
//! The data root holds one small file, `layout`, whose one line names the version of the folders'
//! arrangement: `layout 1` and a line feed. An older Pluto refuses a newer layout rather than
//! misread it; a root that holds files but no `layout` is not Pluto's, or was damaged, and is
//! refused too. The file is outside input, read bounded, and fuzzed (`fuzz/`); each version Pluto
//! ever wrote has its file in `corpus/data-layout/`, which the tests read.
//!
//! The versions:
//! - 1: the data root as M2.0c made it, holding only this file.

use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use pluto_base::error::{ErrorClass, ErrorCode};

use crate::durable::write_durably;

/// The layout this Pluto writes and the newest it reads.
pub const CURRENT: u32 = 1;

/// The file's name, in the data root.
pub const FILE_NAME: &str = "layout";

/// The most bytes the file may hold: its one line, with room to spare.
const MAX_BYTES: u64 = 32;

/// The code of a layout newer than this Pluto knows.
pub const LAYOUT_NEWER: ErrorCode = ErrorCode::new(
    "platform-layout-newer",
    ErrorClass::PersonMustAct,
    "{path} holds layout {found}, newer than the {known} this Pluto knows: update Pluto",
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
    /// A layout newer than [`CURRENT`].
    Newer {
        /// The layout file.
        path: PathBuf,
        /// The version it names.
        found: u32,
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
                ("found", found),
                ("known", &CURRENT),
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

/// The version a layout file's bytes name, or `None` if they do not hold exactly `layout <n>` and
/// a line feed, `<n>` a decimal number from 1 without leading zeros.
pub fn parse(bytes: &[u8]) -> Option<u32> {
    let digits = bytes.strip_prefix(b"layout ")?.strip_suffix(b"\n")?;
    let well_formed =
        !digits.is_empty() && digits[0] != b'0' && digits.iter().all(u8::is_ascii_digit);
    if !well_formed {
        return None;
    }
    std::str::from_utf8(digits).ok()?.parse().ok()
}

/// The bytes of the layout file for `version`.
pub fn encode(version: u32) -> Vec<u8> {
    format!("layout {version}\n").into_bytes()
}

/// The data root's layout version, after checking that this Pluto can use it. An empty or new data
/// root gets the current layout, written durably; the root must exist.
pub fn open(data_root: &Path) -> Result<u32, LayoutError> {
    let path = data_root.join(FILE_NAME);
    let failed = |path: &Path, error| LayoutError::Failed {
        path: path.to_owned(),
        error,
    };
    let mut bytes = Vec::new();
    match File::open(&path).and_then(|file| file.take(MAX_BYTES + 1).read_to_end(&mut bytes)) {
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let mut entries = fs::read_dir(data_root).map_err(|error| failed(data_root, error))?;
            if entries.next().is_some() {
                return Err(LayoutError::Missing {
                    path: data_root.to_owned(),
                });
            }
            write_durably(&path, &encode(CURRENT)).map_err(|error| failed(&path, error.error))?;
            return Ok(CURRENT);
        }
        Err(error) => return Err(failed(&path, error)),
    }
    match parse(&bytes) {
        Some(found) if found > CURRENT => Err(LayoutError::Newer { path, found }),
        Some(version) => Ok(version),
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

    #[test]
    fn parse_reads_only_the_exact_line() {
        assert_eq!(parse(b"layout 1\n"), Some(1));
        assert_eq!(parse(b"layout 4294967295\n"), Some(u32::MAX));
        for refused in [
            &b""[..],
            b"layout 1",
            b"layout 1\r\n",
            b"layout 01\n",
            b"layout 0\n",
            b"layout -1\n",
            b"layout +1\n",
            b"layout  1\n",
            b"Layout 1\n",
            b"layout 1\n\n",
            b"layout 4294967296\n",
            b"layout \n",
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
    fn a_new_root_gets_the_current_layout_and_reads_it_back() {
        let root = scratch("layout-new");
        assert_eq!(open(&root).unwrap(), CURRENT);
        assert_eq!(fs::read(root.join(FILE_NAME)).unwrap(), encode(CURRENT));
        assert_eq!(open(&root).unwrap(), CURRENT);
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
        write_durably(&root.join(FILE_NAME), &encode(CURRENT + 1)).unwrap();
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

    /// The corpus (docs/adr/0048-fuzzing-with-cargo-fuzz-replayed-as-tests.md): every version Pluto
    /// ever wrote has its file in `corpus/data-layout/<version>/`, and this Pluto reads each.
    #[test]
    fn every_version_in_the_corpus_is_read() {
        let corpus = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus/data-layout");
        let mut found = Vec::new();
        for entry in fs::read_dir(&corpus).unwrap() {
            let entry = entry.unwrap();
            let version: u32 = entry.file_name().to_str().unwrap().parse().unwrap();
            let root = entry.path();
            assert_eq!(open(&root).unwrap(), version, "{}", root.display());
            found.push(version);
        }
        found.sort_unstable();
        assert_eq!(
            found,
            (1..=CURRENT).collect::<Vec<_>>(),
            "each version has its file in the corpus"
        );
    }
}

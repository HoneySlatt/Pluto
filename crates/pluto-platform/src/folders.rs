//! Pluto's four roots on each system (docs/adr/0063-plutos-name-and-its-data-folders.md).
//!
//! | Root | Linux and other Unix | macOS | Windows |
//! |---|---|---|---|
//! | config | `$XDG_CONFIG_HOME/pluto` | `~/Library/Application Support/<id>/config` | `%APPDATA%\Pluto\config` |
//! | data | `$XDG_DATA_HOME/pluto` | `~/Library/Application Support/<id>/data` | `%LOCALAPPDATA%\Pluto\data` |
//! | state | `$XDG_STATE_HOME/pluto` | `~/Library/Application Support/<id>/state` | `%LOCALAPPDATA%\Pluto\state` |
//! | cache | `$XDG_CACHE_HOME/pluto` | `~/Library/Caches/<id>` | `%LOCALAPPDATA%\Pluto\cache` |
//!
//! `<id>` is [`crate::APPLICATION_ID`]. An XDG variable that is unset, empty or not absolute takes
//! its default under `$HOME` (`.config`, `.local/share`, `.local/state`, `.cache`), as the XDG
//! specification says. `PLUTO_HOME`, when set, puts the four under one root, for tests and
//! profiles; it must be absolute.
//!
//! The roots are resolved once, by whoever starts a program, and passed on: a session's unit
//! never reads them again from an environment that may differ (docs/adr/0043-each-session-in-its-own-unit.md).

use std::ffi::OsString;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use pluto_base::error::{ErrorClass, ErrorCode};

/// The code of a `PLUTO_HOME` that is set but not an absolute path.
pub const HOME_NOT_ABSOLUTE: ErrorCode = ErrorCode::new(
    "platform-home-not-absolute",
    ErrorClass::PersonMustAct,
    "PLUTO_HOME is {value}: it must be an absolute path, or unset",
);

/// The code of a system that does not say where a user's folders are.
pub const FOLDER_UNKNOWN: ErrorCode = ErrorCode::new(
    "platform-folder-unknown",
    ErrorClass::PersonMustAct,
    "{variable} is unset or not absolute: Pluto cannot tell where its folders go; set PLUTO_HOME",
);

/// The code of a root folder that could not be created.
pub const FOLDER_FAILED: ErrorCode = ErrorCode::new(
    "platform-folder-failed",
    ErrorClass::Outside,
    "{path} could not be created: {reason}",
);

/// The system whose conventions place the folders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum System {
    /// Linux and the other Unix systems but macOS: the XDG base directories.
    Unix,
    /// macOS: `~/Library`.
    MacOs,
    /// Windows: the roaming and local application data folders.
    Windows,
}

impl System {
    /// The system this program runs on.
    pub const fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::MacOs
        } else if cfg!(windows) {
            Self::Windows
        } else {
            Self::Unix
        }
    }
}

/// Pluto's four roots.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Roots {
    /// The owner's settings.
    pub config: PathBuf,
    /// The truth: the sessions' folders and the server's own records.
    pub data: PathBuf,
    /// What is derived or belongs to this machine: the index, diagnostics.
    pub state: PathBuf,
    /// What may be deleted at any time.
    pub cache: PathBuf,
}

/// Why the roots could not be found or made.
#[derive(Debug)]
pub enum FolderError {
    /// `PLUTO_HOME` is set but not absolute.
    HomeNotAbsolute {
        /// Its value.
        value: OsString,
    },
    /// A variable the system's convention needs is unset or not absolute.
    Unknown {
        /// The variable's name.
        variable: &'static str,
    },
    /// A root could not be created.
    Failed {
        /// The folder.
        path: PathBuf,
        /// The system's error.
        error: io::Error,
    },
}

impl FolderError {
    /// The error's stable code.
    pub const fn code(&self) -> ErrorCode {
        match self {
            Self::HomeNotAbsolute { .. } => HOME_NOT_ABSOLUTE,
            Self::Unknown { .. } => FOLDER_UNKNOWN,
            Self::Failed { .. } => FOLDER_FAILED,
        }
    }
}

impl fmt::Display for FolderError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Self::HomeNotAbsolute { value } => {
                HOME_NOT_ABSOLUTE.render(&[("value", &format!("{:?}", value))])
            }
            Self::Unknown { variable } => FOLDER_UNKNOWN.render(&[("variable", variable)]),
            Self::Failed { path, error } => {
                FOLDER_FAILED.render(&[("path", &path.display()), ("reason", error)])
            }
        };
        formatter.write_str(&text)
    }
}

impl std::error::Error for FolderError {}

impl Roots {
    /// The roots of this program's system, from its environment.
    pub fn from_environment() -> Result<Self, FolderError> {
        Self::resolve(System::current(), |name| std::env::var_os(name))
    }

    /// The roots on `system`, reading each variable through `variable`.
    pub fn resolve(
        system: System,
        variable: impl Fn(&str) -> Option<OsString>,
    ) -> Result<Self, FolderError> {
        if let Some(home) = variable("PLUTO_HOME") {
            let root = PathBuf::from(&home);
            if !root.is_absolute() {
                return Err(FolderError::HomeNotAbsolute { value: home });
            }
            return Ok(Self::under(&root));
        }
        let absolute = |name: &'static str| {
            variable(name)
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
        };
        let required =
            |name: &'static str| absolute(name).ok_or(FolderError::Unknown { variable: name });
        match system {
            System::Unix => {
                let home = required("HOME")?;
                let folder = crate::NAME.to_lowercase();
                let xdg = |name: &'static str, default: &str| {
                    absolute(name)
                        .unwrap_or_else(|| home.join(default))
                        .join(&folder)
                };
                Ok(Self {
                    config: xdg("XDG_CONFIG_HOME", ".config"),
                    data: xdg("XDG_DATA_HOME", ".local/share"),
                    state: xdg("XDG_STATE_HOME", ".local/state"),
                    cache: xdg("XDG_CACHE_HOME", ".cache"),
                })
            }
            System::MacOs => {
                let library = required("HOME")?.join("Library");
                let support = library
                    .join("Application Support")
                    .join(crate::APPLICATION_ID);
                Ok(Self {
                    config: support.join("config"),
                    data: support.join("data"),
                    state: support.join("state"),
                    cache: library.join("Caches").join(crate::APPLICATION_ID),
                })
            }
            System::Windows => {
                let roaming = required("APPDATA")?.join(crate::NAME);
                let local = required("LOCALAPPDATA")?.join(crate::NAME);
                Ok(Self {
                    config: roaming.join("config"),
                    data: local.join("data"),
                    state: local.join("state"),
                    cache: local.join("cache"),
                })
            }
        }
    }

    /// The four roots under one folder, as `PLUTO_HOME` asks.
    fn under(root: &Path) -> Self {
        Self {
            config: root.join("config"),
            data: root.join("data"),
            state: root.join("state"),
            cache: root.join("cache"),
        }
    }

    /// Creates each root that does not exist, and the folders above it, readable by the owner
    /// alone on Unix (mode 0700, whatever the umask). Folders that exist are left as they are.
    pub fn create(&self) -> Result<(), FolderError> {
        for path in [&self.config, &self.data, &self.state, &self.cache] {
            create_private_folder(path).map_err(|error| FolderError::Failed {
                path: path.clone(),
                error,
            })?;
        }
        Ok(())
    }
}

/// Creates `path` and its missing parents, mode 0700 on Unix.
pub(crate) fn create_private_folder(path: &Path) -> io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn environment(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
        let map: HashMap<String, OsString> = pairs
            .iter()
            .map(|(key, value)| (key.to_string(), OsString::from(value)))
            .collect();
        move |name| map.get(name).cloned()
    }

    #[cfg(unix)]
    #[test]
    fn unix_follows_xdg_and_its_defaults() {
        let roots = Roots::resolve(
            System::Unix,
            environment(&[
                ("HOME", "/home/a"),
                ("XDG_DATA_HOME", "/data"),
                ("XDG_STATE_HOME", "relative"),
            ]),
        )
        .unwrap();
        assert_eq!(roots.config, Path::new("/home/a/.config/pluto"));
        assert_eq!(roots.data, Path::new("/data/pluto"));
        assert_eq!(
            roots.state,
            Path::new("/home/a/.local/state/pluto"),
            "a relative XDG variable is ignored"
        );
        assert_eq!(roots.cache, Path::new("/home/a/.cache/pluto"));
    }

    #[cfg(unix)]
    #[test]
    fn macos_uses_the_library() {
        let roots = Roots::resolve(System::MacOs, environment(&[("HOME", "/Users/a")])).unwrap();
        let support = "/Users/a/Library/Application Support/io.github.HoneySlatt.Pluto";
        assert_eq!(roots.config, Path::new(support).join("config"));
        assert_eq!(roots.data, Path::new(support).join("data"));
        assert_eq!(roots.state, Path::new(support).join("state"));
        assert_eq!(
            roots.cache,
            Path::new("/Users/a/Library/Caches/io.github.HoneySlatt.Pluto")
        );
    }

    #[cfg(windows)]
    #[test]
    fn windows_uses_the_application_data_folders() {
        let roots = Roots::resolve(
            System::Windows,
            environment(&[
                (r"APPDATA", r"C:\Users\a\AppData\Roaming"),
                ("LOCALAPPDATA", r"C:\Users\a\AppData\Local"),
            ]),
        )
        .unwrap();
        assert_eq!(
            roots.config,
            Path::new(r"C:\Users\a\AppData\Roaming\Pluto\config")
        );
        assert_eq!(
            roots.data,
            Path::new(r"C:\Users\a\AppData\Local\Pluto\data")
        );
        assert_eq!(
            roots.state,
            Path::new(r"C:\Users\a\AppData\Local\Pluto\state")
        );
        assert_eq!(
            roots.cache,
            Path::new(r"C:\Users\a\AppData\Local\Pluto\cache")
        );
    }

    #[test]
    fn pluto_home_puts_every_root_under_it() {
        let home = std::env::temp_dir().join("pluto-home");
        let home_text = home.to_str().unwrap();
        for system in [System::Unix, System::MacOs, System::Windows] {
            let roots = Roots::resolve(system, environment(&[("PLUTO_HOME", home_text)])).unwrap();
            assert_eq!(roots, Roots::under(&home));
        }
    }

    #[test]
    fn a_relative_or_empty_pluto_home_is_refused() {
        for value in ["relative/path", ""] {
            let error = Roots::resolve(System::current(), environment(&[("PLUTO_HOME", value)]))
                .unwrap_err();
            assert_eq!(
                error.code().name(),
                "platform-home-not-absolute",
                "{value:?}"
            );
        }
    }

    #[test]
    fn a_missing_home_is_named() {
        let error = Roots::resolve(System::Unix, environment(&[])).unwrap_err();
        assert!(
            matches!(error, FolderError::Unknown { variable: "HOME" }),
            "{error}"
        );
        let error = Roots::resolve(System::Windows, environment(&[])).unwrap_err();
        assert!(
            matches!(
                error,
                FolderError::Unknown {
                    variable: "APPDATA"
                }
            ),
            "{error}"
        );
    }

    #[test]
    fn this_systems_roots_resolve_and_are_created_private() {
        let home = crate::durable::tests::scratch("roots");
        let roots = Roots::resolve(
            System::current(),
            environment(&[("PLUTO_HOME", home.to_str().unwrap())]),
        )
        .unwrap();
        roots.create().unwrap();
        roots.create().unwrap(); // a second time leaves them
        for path in [&roots.config, &roots.data, &roots.state, &roots.cache] {
            assert!(path.is_dir(), "{}", path.display());
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
                assert_eq!(mode, 0o700, "{}", path.display());
            }
        }
    }
}

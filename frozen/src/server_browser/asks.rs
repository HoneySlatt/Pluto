//! What a page of the server's browser asks of the owner's machine: to choose in a list, which the
//! headless browser cannot draw, to choose files, and to save what it downloaded. Files go by HTTP
//! beside the stream (`apps/server/src/preview/ServerBrowserStream.ts`).

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;
use zeroize::Zeroizing;

use crate::http::{Cancel, Patience};

/// A `<select>` that was pressed, its place in the page's CSS pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct SelectMenu {
    pub id: String,
    pub options: Vec<SelectOption>,
    pub selected: Option<usize>,
    /// Left, top, width and height.
    pub place: [f32; 4],
}

#[derive(Clone, Debug, PartialEq)]
pub struct SelectOption {
    pub label: String,
    pub disabled: bool,
}

/// A page's request for files.
#[derive(Clone, Debug, PartialEq)]
pub struct FileChooser {
    pub id: String,
    pub multiple: bool,
    /// The input's `accept`.
    pub accept: String,
    /// The owner is choosing, or the files are on their way.
    pub busy: bool,
}

/// A file the page downloaded, which the server holds.
#[derive(Clone, Debug, PartialEq)]
pub struct Download {
    pub id: String,
    pub name: String,
    /// None when the server did not say.
    pub bytes: Option<u64>,
}

pub(super) fn select_menu(message: &Value) -> Option<SelectMenu> {
    let number = |name: &str| message[name].as_f64().map(|n| n as f32);
    let options = message["options"].as_array()?.iter().map(|option| {
        Some(SelectOption {
            label: option["label"].as_str()?.to_owned(),
            disabled: option["disabled"] == true,
        })
    });
    Some(SelectMenu {
        id: message["id"].as_str()?.to_owned(),
        options: options.collect::<Option<_>>()?,
        // -1 when none is.
        selected: message["selectedIndex"]
            .as_u64()
            .map(|index| index as usize),
        place: [
            number("x")?,
            number("y")?,
            number("width")?,
            number("height")?,
        ],
    })
}

pub(super) fn file_chooser(message: &Value) -> Option<FileChooser> {
    Some(FileChooser {
        id: message["id"].as_str()?.to_owned(),
        multiple: message["multiple"].as_bool()?,
        accept: message["accept"].as_str()?.to_owned(),
        busy: false,
    })
}

pub fn download(message: &Value) -> Option<Download> {
    Some(Download {
        id: message["id"].as_str()?.to_owned(),
        name: message["fileName"].as_str()?.to_owned(),
        bytes: message["sizeBytes"].as_u64(),
    })
}

/// The file names' endings that an input's `accept` names. None when it names something else too, a
/// type whose endings are not known here: every file is then offered.
pub fn endings(accept: &str) -> Option<Vec<String>> {
    let mut endings = Vec::new();
    for kind in accept.split(',').map(str::trim).filter(|k| !k.is_empty()) {
        let kind = kind.to_ascii_lowercase();
        let known: &[&str] = match kind.as_str() {
            "image/*" => &["png", "jpg", "jpeg", "gif", "webp", "svg", "bmp", "avif"],
            "image/png" => &["png"],
            "image/jpeg" => &["jpg", "jpeg"],
            "image/gif" => &["gif"],
            "image/webp" => &["webp"],
            "image/svg+xml" => &["svg"],
            "application/pdf" => &["pdf"],
            "application/json" => &["json"],
            "application/zip" => &["zip"],
            "text/csv" => &["csv"],
            "text/plain" => &["txt", "text", "log"],
            _ => match kind.strip_prefix('.') {
                Some(ending) if !ending.is_empty() => {
                    endings.push(ending.to_owned());
                    continue;
                }
                _ => return None,
            },
        };
        endings.extend(known.iter().map(|ending| (*ending).to_owned()));
    }
    (!endings.is_empty()).then_some(endings)
}

/// The most the server takes at once.
const MOST_BYTES: u64 = 100 * 1024 * 1024;
const MOST_FILES: usize = 20;
/// The largest download saved from here: it is held in memory on its way.
const MOST_SAVED: u64 = 1024 * 1024 * 1024;
/// How many downloads of a tab the server keeps: an older one is gone.
pub const DOWNLOADS_KEPT: usize = 20;

/// A tab on its server, as the requests beside its stream name it.
#[derive(Clone)]
pub struct Place {
    pub server: String,
    pub token: Zeroizing<String>,
    pub thread: String,
    pub tab: String,
}

impl Place {
    fn address(&self, route: &str, name: &str, id: &str) -> Result<url::Url, String> {
        let mut url = url::Url::parse(self.server.trim()).map_err(|error| error.to_string())?;
        url.set_path(&format!("/api/preview-stream/{route}"));
        url.query_pairs_mut()
            .clear()
            .append_pair("threadId", &self.thread)
            .append_pair("tabId", &self.tab)
            .append_pair(name, id);
        Ok(url)
    }

    /// Gives the files at `paths` to the page that asked by `chooser`; none tells it that the owner
    /// chose nothing.
    pub fn send_files(&self, chooser: &str, paths: &[PathBuf]) -> Result<(), String> {
        let url = self.address("upload", "chooser", chooser)?;
        if paths.len() > MOST_FILES {
            return Err(format!("A page takes {MOST_FILES} files at once at most."));
        }
        let size = |path: &PathBuf| std::fs::metadata(path).map_or(0, |file| file.len());
        if paths.iter().map(size).sum::<u64>() > MOST_BYTES {
            return Err("A page takes 100 MB of files at once at most.".into());
        }
        let boundary = format!("pluto-{}", uuid::Uuid::new_v4());
        let body = form(&boundary, paths)?;
        let kind = format!("multipart/form-data; boundary={boundary}");
        let patience = Patience {
            time: Duration::from_secs(120),
            bytes: 64 * 1024,
        };
        let upload = Some((kind.as_str(), body.as_slice()));
        let (status, answer) =
            crate::http::call(&url, &self.token, upload, patience, &Cancel::default())?;
        told(status, &answer)
    }

    /// The bytes of `download`.
    pub fn fetch(&self, download: &Download) -> Result<Vec<u8>, String> {
        let most = download.bytes.unwrap_or(MOST_SAVED);
        if most > MOST_SAVED {
            return Err("It is larger than 1 GB.".into());
        }
        let url = self.address("download", "id", &download.id)?;
        let patience = Patience {
            time: Duration::from_secs(30),
            bytes: most + 64 * 1024,
        };
        let (status, body) =
            crate::http::call(&url, &self.token, None, patience, &Cancel::default())?;
        told(status, &body)?;
        if download
            .bytes
            .is_some_and(|bytes| bytes != body.len() as u64)
        {
            return Err("It did not come whole.".into());
        }
        Ok(body)
    }
}

/// The server's reason for a refusal.
fn told(status: u16, answer: &[u8]) -> Result<(), String> {
    if (200..300).contains(&status) {
        return Ok(());
    }
    let reason = String::from_utf8_lossy(answer).trim().to_owned();
    Err(if reason.is_empty() {
        format!("The server answered {status}.")
    } else {
        reason
    })
}

/// The form a browser sends for the files at `paths`, each a part named `file`.
fn form(boundary: &str, paths: &[PathBuf]) -> Result<Vec<u8>, String> {
    let mut body = Vec::new();
    for path in paths {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let bytes = std::fs::read(path).map_err(|error| format!("{name}: {error}"))?;
        // What a form's part cannot hold in its name, as browsers write it.
        let written = name
            .replace('"', "%22")
            .replace('\r', "%0D")
            .replace('\n', "%0A");
        let kind = media_type(path);
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; \
                 filename=\"{written}\"\r\nContent-Type: {kind}\r\n\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(&bytes);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    Ok(body)
}

/// The type a page reads in `File.type`, by the name's ending.
fn media_type(path: &Path) -> &'static str {
    let ending = path.extension().unwrap_or_default().to_string_lossy();
    match ending.to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "avif" => "image/avif",
        "bmp" => "image/bmp",
        "pdf" => "application/pdf",
        "json" => "application/json",
        "zip" => "application/zip",
        "csv" => "text/csv",
        "html" | "htm" => "text/html",
        "txt" | "text" | "log" => "text/plain",
        "md" => "text/markdown",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    use super::*;

    /// Answers one request with `answer`; gives back what was asked.
    fn once(answer: &'static [u8]) -> (Place, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let place = Place {
            server: format!("http://{}", listener.local_addr().unwrap()),
            token: Zeroizing::new("secret".into()),
            thread: "a thread".into(),
            tab: "tab".into(),
        };
        let asked = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut asked = Vec::new();
            let mut chunk = [0; 4096];
            loop {
                let text = String::from_utf8_lossy(&asked).into_owned();
                if let Some((head, body)) = text.split_once("\r\n\r\n") {
                    let length = head
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length:")?
                                .trim()
                                .parse()
                                .ok()
                        })
                        .unwrap_or(0);
                    if body.len() >= length {
                        stream.write_all(answer).unwrap();
                        return text;
                    }
                }
                let read = stream.read(&mut chunk).unwrap();
                assert!(read > 0, "cut: {text}");
                asked.extend_from_slice(&chunk[..read]);
            }
        });
        (place, asked)
    }

    #[test]
    fn files_go_to_the_page_as_a_browser_sends_them() {
        let folder = std::env::temp_dir().join(format!("pluto-files-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&folder).unwrap();
        let path = folder.join("a \"b\".json");
        std::fs::write(&path, "{}").unwrap();
        let (place, asked) = once(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n");
        assert_eq!(place.send_files("7", &[path]), Ok(()));
        let asked = asked.join().unwrap();
        assert!(
            asked.starts_with(
                "POST /api/preview-stream/upload?threadId=a+thread&tabId=tab&chooser=7 HTTP/1.1"
            ),
            "{asked}"
        );
        assert!(asked.contains("Authorization: Bearer secret\r\n"));
        assert!(asked.contains(
            "Content-Disposition: form-data; name=\"file\"; filename=\"a %22b%22.json\"\r\n\
             Content-Type: application/json\r\n\r\n{}\r\n--"
        ));
        std::fs::remove_dir_all(folder).unwrap();

        // Nothing chosen: an empty form.
        let (place, asked) =
            once(b"HTTP/1.1 409 Conflict\r\nContent-Length: 4\r\nConnection: close\r\n\r\nLate");
        assert_eq!(place.send_files("7", &[]), Err("Late".into()));
        let asked = asked.join().unwrap();
        let body = asked.split_once("\r\n\r\n").unwrap().1;
        assert!(body.starts_with("--pluto-") && body.ends_with("--\r\n"));
        assert!(!body.contains("file"));
    }

    #[test]
    fn a_download_is_fetched_by_its_id() {
        let (place, asked) =
            once(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\nConnection: close\r\n\r\nabc");
        let mut download = Download {
            id: "d 1".into(),
            name: "report.csv".into(),
            bytes: Some(3),
        };
        assert_eq!(place.fetch(&download).as_deref(), Ok(&b"abc"[..]));
        let asked = asked.join().unwrap();
        assert!(asked.starts_with(
            "GET /api/preview-stream/download?threadId=a+thread&tabId=tab&id=d+1 HTTP/1.1"
        ));
        // The link is cut on the way, or what comes is not what was offered.
        for answer in [
            &b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\nConnection: close\r\n\r\nab"[..],
            b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\nab",
        ] {
            let (place, asked) = once(answer);
            assert!(place.fetch(&download).is_err());
            asked.join().unwrap();
        }
        download.bytes = Some(MOST_SAVED + 1);
        assert!(place.fetch(&download).is_err());
    }

    #[test]
    fn a_choosers_kinds_are_endings_or_every_file() {
        let of = |accept: &str| endings(accept).map(|endings| endings.join(" "));
        assert_eq!(
            of(".PNG, .tar.gz,application/pdf").as_deref(),
            Some("png tar.gz pdf")
        );
        assert_eq!(of(""), None);
        assert_eq!(of(".csv,application/x-unknown"), None);
    }
}

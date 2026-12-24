//! What tests of a forge's pages need besides the pages: a site that serves pictures.

use std::io::{Read as _, Write as _};
use std::sync::mpsc::{Receiver, channel};

/// A server that answers each connection as `answer` says from the path asked, and what it was
/// asked.
pub(crate) fn site(
    answer: impl Fn(&str) -> Vec<u8> + Send + 'static,
) -> (String, Receiver<String>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let (asked, heard) = channel();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut request = [0; 2048];
            let read = stream.read(&mut request).unwrap();
            let request = String::from_utf8_lossy(&request[..read]).into_owned();
            let path = request.split(' ').nth(1).unwrap().to_owned();
            if asked.send(path.clone()).is_err() {
                return;
            }
            stream.write_all(&answer(&path)).unwrap();
        }
    });
    (origin, heard)
}

/// The answer that holds a picture.
pub(crate) fn picture() -> Vec<u8> {
    let mut png = Vec::new();
    image::RgbaImage::new(40, 30)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", png.len());
    [head.into_bytes(), png].concat()
}

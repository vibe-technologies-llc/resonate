use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    thread,
};

use flate2::{Compression, write::GzEncoder};

pub const VERSION_LINE: &str =
    "soloist 1.3.7.296 build 1786989713 (20260817) (gb24005ef46) (linux/x86_64)";

#[cfg(unix)]
pub fn script_printing(line: &str) -> Vec<u8> {
    format!("#!/bin/sh\necho '{line}'\n").into_bytes()
}

#[cfg(unix)]
pub fn script_exiting(code: i32) -> Vec<u8> {
    format!("#!/bin/sh\nexit {code}\n").into_bytes()
}

pub fn archive_holding(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut builder = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::fast()));

    for (name, body) in entries {
        let mut header = tar::Header::new_gnu();

        header.as_mut_bytes()[..name.len()].copy_from_slice(name.as_bytes());
        header.set_size(body.len() as u64);
        header.set_mode(0o644);
        header.set_entry_type(tar::EntryType::Regular);
        header.set_cksum();
        builder.append(&header, *body).expect("an entry appended");
    }

    builder
        .into_inner()
        .expect("an archive finished")
        .finish()
        .expect("a stream finished")
}

pub struct Cdn {
    pub url: String,
}

impl Cdn {
    pub fn serving(file: &'static str, body: Vec<u8>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a local port");
        let url = format!(
            "http://{}/",
            listener.local_addr().expect("a bound address")
        );

        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else {
                    return;
                };
                answer(stream, file, &body);
            }
        });

        Self { url }
    }
}

fn answer(mut stream: TcpStream, file: &str, body: &[u8]) {
    let mut reader = BufReader::new(stream.try_clone().expect("a cloned stream"));
    let mut request_line = String::new();

    if reader.read_line(&mut request_line).is_err() {
        return;
    }
    loop {
        let mut header = String::new();

        match reader.read_line(&mut header) {
            Ok(0) | Err(_) => return,
            Ok(_) if header == "\r\n" => break,
            Ok(_) => {}
        }
    }

    let found = request_line.split(' ').nth(1) == Some(&format!("/{file}"));
    let head = if found {
        format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
    } else {
        "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned()
    };

    let _ = stream.write_all(head.as_bytes());
    if found {
        let _ = stream.write_all(body);
    }
}

#[cfg(unix)]
pub fn written_script(folder: &std::path::Path, body: &[u8]) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;

    let program = folder.join("soloist");

    std::fs::write(&program, body).expect("a script written");
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755))
        .expect("a script made executable");
    program
}

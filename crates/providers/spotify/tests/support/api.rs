use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::Arc,
    thread,
};

use parking_lot::Mutex;
use resonate_providers::{Bearer, Bearing, Granted, Unbearing};
use resonate_spotify::{Endpoints, Spotify, WebAsker};

pub struct Canned {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: String,
}

impl Canned {
    pub fn json(body: &str) -> Self {
        Self {
            status: 200,
            headers: vec![("Content-Type", "application/json".to_owned())],
            body: body.to_owned(),
        }
    }

    pub fn status(status: u16) -> Self {
        Self {
            status,
            ..Self::json("{}")
        }
    }

    pub fn retry_after(status: u16, seconds: &str) -> Self {
        Self {
            headers: vec![("Retry-After", seconds.to_owned())],
            ..Self::status(status)
        }
    }
}

#[derive(Clone, Debug)]
pub struct Asked {
    pub method: String,
    pub path: String,
    pub query: String,
    pub authorization: Option<String>,
    pub user_agent: Option<String>,
    pub body: String,
}

type Answering = dyn Fn(&Asked, usize) -> Canned + Send + Sync;

pub struct Fake {
    url: String,
    heard: Arc<Mutex<Vec<Asked>>>,
}

impl Fake {
    pub fn serving(answering: impl Fn(&Asked, usize) -> Canned + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a local port");
        let url = format!("http://{}", listener.local_addr().expect("a bound address"));
        let heard = Arc::new(Mutex::new(Vec::new()));
        let noted = Arc::clone(&heard);
        let answering: Arc<Answering> = Arc::new(answering);

        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else {
                    return;
                };

                answer(stream, &noted, answering.as_ref());
            }
        });

        Self { url, heard }
    }

    pub fn endpoints(&self) -> Endpoints {
        Endpoints {
            api: format!("{}/v1/", self.url),
            images: format!("{}/image/", self.url),
        }
    }

    pub fn asker(&self, bearer: Arc<dyn Bearer>) -> WebAsker {
        WebAsker::new(bearer, self.endpoints())
    }

    pub fn spotify(&self, bearer: Arc<dyn Bearer>) -> Spotify {
        Spotify::at(bearer, self.endpoints(), None)
    }

    pub fn heard(&self) -> Vec<Asked> {
        self.heard.lock().clone()
    }
}

fn answer(stream: TcpStream, heard: &Mutex<Vec<Asked>>, answering: &Answering) {
    let mut reader = BufReader::new(stream);
    let mut request_line = String::new();

    if reader.read_line(&mut request_line).is_err() {
        return;
    }

    let mut authorization = None;
    let mut user_agent = None;
    let mut length = 0;

    loop {
        let mut header = String::new();

        match reader.read_line(&mut header) {
            Ok(0) | Err(_) => return,
            Ok(_) if header == "\r\n" => break,
            Ok(_) => {}
        }

        let Some((name, value)) = header.split_once(':') else {
            continue;
        };
        let value = value.trim().to_owned();
        match name.to_ascii_lowercase().as_str() {
            "authorization" => authorization = Some(value),
            "user-agent" => user_agent = Some(value),
            "content-length" => length = value.parse().unwrap_or_default(),
            _ => {}
        }
    }

    let mut body = vec![0_u8; length];

    if reader.read_exact(&mut body).is_err() {
        return;
    }

    let mut parts = request_line.split(' ');

    let method = parts.next().unwrap_or_default().to_owned();
    let target = parts.next().unwrap_or_default();
    let (path, query) = target.split_once('?').unwrap_or((target, ""));

    let asked = Asked {
        method,
        path: path.to_owned(),
        query: query.to_owned(),
        authorization,
        user_agent,
        body: String::from_utf8_lossy(&body).into_owned(),
    };
    let before = heard.lock().len();

    let canned = answering(&asked, before);

    heard.lock().push(asked);

    let mut written = format!(
        "HTTP/1.1 {} Canned\r\nContent-Length: {}\r\nConnection: close\r\n",
        canned.status,
        canned.body.len()
    );

    for (name, value) in &canned.headers {
        written.push_str(&format!("{name}: {value}\r\n"));
    }

    written.push_str("\r\n");

    let mut stream = reader.into_inner();

    let _ = stream.write_all(written.as_bytes());
    let _ = stream.write_all(canned.body.as_bytes());
}

pub struct Tokens {
    scopes: &'static str,
    standing: Mutex<Standing>,
}

struct Standing {
    next: usize,
    refused: Vec<String>,
    unbearing: Option<Unbearing>,
}

impl Tokens {
    pub fn granting(scopes: &'static str) -> Arc<Self> {
        Arc::new(Self {
            scopes,
            standing: Mutex::new(Standing {
                next: 1,
                refused: Vec::new(),
                unbearing: None,
            }),
        })
    }

    pub fn unable(unbearing: Unbearing) -> Arc<Self> {
        let tokens = Self::granting("");

        tokens.standing.lock().unbearing = Some(unbearing);
        tokens
    }

    pub fn refused_tokens(&self) -> Vec<String> {
        self.standing.lock().refused.clone()
    }
}

impl Bearer for Tokens {
    fn bearing(&self) -> Result<Bearing, Unbearing> {
        let standing = self.standing.lock();

        if let Some(unbearing) = standing.unbearing {
            return Err(unbearing);
        }
        Ok(Bearing {
            token: format!("token-{}", standing.next),
            granted: Granted::of(self.scopes),
        })
    }

    fn refused(&self, token: &str) {
        let mut standing = self.standing.lock();

        standing.refused.push(token.to_owned());
        standing.next += 1;
    }
}

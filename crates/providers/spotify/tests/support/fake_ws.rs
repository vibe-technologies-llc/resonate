use std::{
    net::{SocketAddr, TcpListener},
    sync::Arc,
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use tungstenite::{Message, accept};

pub struct Fake {
    addr: SocketAddr,
    frames: Arc<Mutex<Vec<String>>>,
    _server: JoinHandle<()>,
}

impl Fake {
    pub fn playing(script: Vec<String>) -> Self {
        Self::serving(script, false)
    }

    pub fn closing(script: Vec<String>) -> Self {
        Self::serving(script, true)
    }

    fn serving(script: Vec<String>, closes: bool) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback listener");
        let addr = listener.local_addr().expect("a bound address");
        let frames = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&frames);

        let server = thread::spawn(move || {
            let Ok((stream, _)) = listener.accept() else {
                return;
            };
            let Ok(mut socket) = accept(stream) else {
                return;
            };

            for event in script {
                if socket.send(Message::text(event)).is_err() {
                    return;
                }
            }

            if closes {
                let _ = socket.close(None);
                let _ = socket.flush();
                return;
            }

            while let Ok(message) = socket.read() {
                if let Message::Text(text) = message {
                    kept.lock().push(text.as_str().to_owned());
                }
            }
        });

        Self {
            addr,
            frames,
            _server: server,
        }
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    pub fn frames_after(&self, count: usize) -> Vec<String> {
        let deadline = Instant::now() + Duration::from_secs(5);
        while self.frames.lock().len() < count && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }

        self.frames.lock().clone()
    }
}

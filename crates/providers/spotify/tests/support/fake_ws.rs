use std::{
    io::ErrorKind,
    net::{SocketAddr, TcpListener},
    sync::{
        Arc,
        mpsc::{self, Sender},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use tungstenite::{Message, accept};

pub struct Fake {
    addr: SocketAddr,
    frames: Arc<Mutex<Vec<String>>>,
    #[cfg_attr(not(unix), allow(dead_code))]
    later: Sender<String>,
    _server: JoinHandle<()>,
}

impl Fake {
    #[cfg_attr(not(unix), allow(dead_code))]
    pub fn open() -> Self {
        Self::serving(Vec::new(), false)
    }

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
        let (later, said_later) = mpsc::channel::<String>();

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

            socket
                .get_ref()
                .set_read_timeout(Some(Duration::from_millis(10)))
                .expect("a read timeout");

            loop {
                while let Ok(event) = said_later.try_recv() {
                    if socket.send(Message::text(event)).is_err() {
                        return;
                    }
                }

                match socket.read() {
                    Ok(Message::Text(text)) => kept.lock().push(text.as_str().to_owned()),
                    Ok(_) => {}
                    Err(tungstenite::Error::Io(error))
                        if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                    Err(_) => return,
                }
            }
        });

        Self {
            addr,
            frames,
            later,
            _server: server,
        }
    }

    #[cfg_attr(not(unix), allow(dead_code))]
    pub fn say(&self, frame: &str) {
        self.later
            .send(frame.to_owned())
            .expect("a server still serving");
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

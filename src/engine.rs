//! The audio engine lives on its own thread, so music keeps playing and
//! advancing while the screen is off or the app is in the background.
use crate::{android, library::Track};
use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink};
use rust_glass::Waker;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

pub enum Cmd {
    Play(Vec<Track>, usize),
    Resume,
    Pause,
    Toggle,
    Next,
    Prev,
    Seek(f32),
    Shuffle(bool),
    Repeat(bool),
}

#[derive(Clone, Default)]
pub struct Snap {
    pub cur: Option<Track>,
    pub qp: usize,
    pub qlen: usize,
    pub playing: bool,
    pub started: bool,
    pub pos: f32,
    pub shuffle: bool,
    pub repeat: bool,
    pub msg: String,
}

pub struct Engine {
    tx: Sender<Cmd>,
    snap: Arc<Mutex<Snap>>,
    waker: Arc<Mutex<Option<Waker>>>,
}

static ENGINE: OnceLock<Engine> = OnceLock::new();

pub fn get() -> &'static Engine {
    ENGINE.get_or_init(|| {
        let (tx, rx) = channel();
        let snap = Arc::new(Mutex::new(Snap::default()));
        let waker = Arc::new(Mutex::new(None));
        let (s, w) = (snap.clone(), waker.clone());
        // The audio stream is not Send, so the engine is built on its own thread.
        std::thread::spawn(move || {
            Eng {
                snap: s,
                waker: w,
                out: None,
                sink: None,
                q: Vec::new(),
                qp: 0,
                playing: false,
                shuffle: false,
                repeat: false,
                rng: 0x9E37_79B9_7F4A_7C15,
                msg: String::new(),
                last: (0, false, None),
            }
            .run(rx)
        });
        Engine { tx, snap, waker }
    })
}

impl Engine {
    pub fn send(&self, c: Cmd) {
        let _ = self.tx.send(c);
    }
    pub fn snap(&self) -> Snap {
        self.snap.lock().unwrap().clone()
    }
    pub fn set_waker(&self, w: Option<Waker>) {
        *self.waker.lock().unwrap() = w;
    }
}

/// Commands from the lock screen, notification and headset buttons.
pub fn remote(code: i32, arg: i64) {
    get().send(match code {
        1 => Cmd::Resume,
        2 => Cmd::Pause,
        3 => Cmd::Next,
        4 => Cmd::Prev,
        5 => Cmd::Seek(arg as f32 / 1000.0),
        6 => Cmd::Toggle,
        _ => return,
    });
}

struct Eng {
    snap: Arc<Mutex<Snap>>,
    waker: Arc<Mutex<Option<Waker>>>,
    out: Option<(OutputStream, OutputStreamHandle)>,
    sink: Option<Sink>,
    q: Vec<Track>,
    qp: usize,
    playing: bool,
    shuffle: bool,
    repeat: bool,
    rng: u64,
    msg: String,
    last: (usize, bool, Option<PathBuf>),
}

impl Eng {
    fn run(mut self, rx: Receiver<Cmd>) {
        loop {
            let mut forced = false;
            match rx.recv_timeout(Duration::from_millis(250)) {
                Ok(c) => {
                    self.handle(c);
                    forced = true;
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            if self.playing && self.sink.as_ref().is_some_and(|s| s.empty()) {
                if self.repeat { self.start(self.qp) } else { self.step(1) }
                forced = true;
            }
            self.publish(forced);
        }
    }

    fn pos(&self) -> f32 {
        self.sink.as_ref().map_or(0.0, |s| s.get_pos().as_secs_f32())
    }

    fn handle(&mut self, c: Cmd) {
        match c {
            Cmd::Play(list, at) => {
                self.q = list;
                self.start(at);
            }
            Cmd::Resume => {
                if let Some(s) = &self.sink {
                    s.play();
                    self.playing = true;
                } else if !self.q.is_empty() {
                    self.start(self.qp);
                }
            }
            Cmd::Pause => {
                if let Some(s) = &self.sink {
                    s.pause();
                }
                self.playing = false;
            }
            Cmd::Toggle => self.handle(if self.playing { Cmd::Pause } else { Cmd::Resume }),
            Cmd::Next => self.step(1),
            Cmd::Prev => {
                if self.pos() > 3.0 { self.start(self.qp) } else { self.step(-1) }
            }
            Cmd::Seek(t) => {
                if let Some(s) = &self.sink {
                    let _ = s.try_seek(Duration::from_secs_f32(t.max(0.0)));
                }
            }
            Cmd::Shuffle(on) => self.shuffle = on,
            Cmd::Repeat(on) => self.repeat = on,
        }
    }

    fn start(&mut self, i: usize) {
        let Some(t) = self.q.get(i) else { return };
        self.qp = i;
        if self.out.is_none() {
            self.out = OutputStream::try_default().ok();
        }
        let Some((_, handle)) = &self.out else {
            self.msg = "No audio output".into();
            return;
        };
        let dec = std::fs::File::open(&t.path).ok().and_then(|f| Decoder::new(std::io::BufReader::new(f)).ok());
        let (Some(dec), Ok(sink)) = (dec, Sink::try_new(handle)) else {
            self.msg = "Can't play this file".into();
            self.playing = false;
            return;
        };
        sink.append(dec);
        self.sink = Some(sink);
        self.playing = true;
        self.msg.clear();
    }

    fn step(&mut self, d: i32) {
        let n = self.q.len();
        if n == 0 {
            return;
        }
        let next = if self.shuffle && n > 1 {
            self.rng ^= self.rng << 13;
            self.rng ^= self.rng >> 7;
            self.rng ^= self.rng << 17;
            (self.qp + 1 + (self.rng % (n as u64 - 1)) as usize) % n
        } else {
            (self.qp as i32 + d).rem_euclid(n as i32) as usize
        };
        self.start(next);
    }

    fn publish(&mut self, forced: bool) {
        let cur = self.q.get(self.qp).cloned();
        let pos = self.pos();
        *self.snap.lock().unwrap() = Snap {
            cur: cur.clone(),
            qp: self.qp,
            qlen: self.q.len(),
            playing: self.playing,
            started: self.sink.is_some(),
            pos,
            shuffle: self.shuffle,
            repeat: self.repeat,
            msg: self.msg.clone(),
        };
        let key = (self.qp, self.playing, cur.as_ref().map(|t| t.path.clone()));
        if forced || key != self.last {
            self.last = key;
            if let Some(t) = &cur {
                android::media_update(&t.title, &t.artist, self.playing, (pos * 1000.0) as i64, (t.secs * 1000.0) as i64);
            }
            if let Some(w) = &*self.waker.lock().unwrap() {
                w.wake();
            }
        }
    }
}

//! Mono: a black and white music player drawn with rust-glass.
mod android;
mod library;

use library::Track;
use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink};
use rust_glass::prelude::*;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

enum Act {
    Song(usize),
    Album(String),
    Artist(String),
}

#[derive(Default)]
struct Mono {
    tracks: Vec<Track>,
    queue: Vec<usize>,
    qp: usize,
    scan: Arc<Mutex<Option<Vec<Track>>>>,
    scanning: bool,
    scanned: bool,
    asked: bool,
    audio: Option<(OutputStream, OutputStreamHandle)>,
    sink: Option<Sink>,
    playing: bool,
    loaded: Option<usize>,
    cover: Option<ImageId>,
    cover_for: Option<usize>,
    lib: bool,
    tab: usize,
    query: String,
    filter: Option<(usize, String)>,
    shuffle: bool,
    repeat: bool,
    drag: Option<f32>,
    rng: u64,
    msg: String,
}

fn clock(s: f32) -> String {
    let s = s.max(0.0) as u32;
    format!("{}:{:02}", s / 60, s % 60)
}

impl Mono {
    fn cur(&self) -> Option<&Track> {
        self.queue.get(self.qp).and_then(|&i| self.tracks.get(i))
    }

    fn pos(&self) -> f32 {
        self.sink.as_ref().map_or(0.0, |s| s.get_pos().as_secs_f32())
    }

    fn start_scan(&mut self, ctx: &Context) {
        self.scanning = true;
        let out = self.scan.clone();
        let waker = ctx.waker();
        std::thread::spawn(move || {
            *out.lock().unwrap() = Some(library::scan());
            if let Some(w) = waker {
                w.wake();
            }
        });
    }

    fn play(&mut self, qi: usize) {
        self.qp = qi;
        let Some(&ti) = self.queue.get(qi) else { return };
        if self.audio.is_none() {
            self.audio = OutputStream::try_default().ok();
        }
        let Some((_, handle)) = &self.audio else {
            self.msg = "No audio output".into();
            return;
        };
        let Ok(sink) = Sink::try_new(handle) else { return };
        let dec = std::fs::File::open(&self.tracks[ti].path).ok().and_then(|f| Decoder::new(std::io::BufReader::new(f)).ok());
        let Some(dec) = dec else {
            self.msg = "Can't play this file".into();
            return;
        };
        sink.append(dec);
        self.sink = Some(sink);
        self.playing = true;
        self.loaded = Some(ti);
        self.msg.clear();
    }

    fn step(&mut self, d: i32) {
        let n = self.queue.len();
        if n == 0 {
            return;
        }
        let next = if self.shuffle && n > 1 {
            if self.rng == 0 {
                self.rng = 0x9E37_79B9_7F4A_7C15;
            }
            self.rng ^= self.rng << 13;
            self.rng ^= self.rng >> 7;
            self.rng ^= self.rng << 17;
            (self.qp + 1 + (self.rng % (n as u64 - 1)) as usize) % n
        } else {
            (self.qp as i32 + d).rem_euclid(n as i32) as usize
        };
        self.play(next);
    }

    fn tick(&mut self, ctx: &mut Context) {
        if !self.scanned && !self.scanning {
            if android::has_permission() {
                self.start_scan(ctx);
            } else {
                if !self.asked {
                    self.asked = true;
                    android::request_permission();
                }
                ctx.request_repaint_after(Duration::from_millis(800));
            }
        }
        if let Some(v) = self.scan.lock().unwrap().take() {
            self.scanning = false;
            self.scanned = true;
            self.tracks = v;
            if self.queue.is_empty() {
                self.queue = (0..self.tracks.len()).collect();
            }
        }
        if self.playing {
            ctx.request_repaint_after(Duration::from_millis(250));
            if self.sink.as_ref().is_some_and(|s| s.empty()) {
                if self.repeat { self.play(self.qp) } else { self.step(1) }
            }
        }
        // Cover of the current song, grayscale, used as the wallpaper.
        let want = self.queue.get(self.qp).copied();
        if want != self.cover_for {
            self.cover_for = want;
            if let Some(old) = self.cover.take() {
                ctx.remove_image(old);
            }
            if let Some((w, h, px)) = want.and_then(|i| library::cover(&self.tracks[i].path, 384)) {
                self.cover = Some(ctx.add_image(w, h, px));
            }
        }
    }

    fn items(&self) -> Vec<(String, Act)> {
        let q = self.query.to_lowercase();
        let hit = |t: &Track| q.is_empty() || format!("{} {} {}", t.title, t.artist, t.album).to_lowercase().contains(&q);
        let song = |i: usize| (format!("{}  ·  {}", self.tracks[i].title, self.tracks[i].artist), Act::Song(i));
        if let Some((kind, key)) = &self.filter {
            let mut v: Vec<usize> = (0..self.tracks.len())
                .filter(|&i| {
                    let t = &self.tracks[i];
                    (if *kind == 1 { &t.album } else { &t.artist }) == key && hit(t)
                })
                .collect();
            if *kind == 1 {
                v.sort_by_key(|&i| self.tracks[i].no);
            }
            return v.into_iter().map(song).collect();
        }
        if self.tab == 0 {
            return (0..self.tracks.len()).filter(|&i| hit(&self.tracks[i])).map(song).collect();
        }
        let mut m: BTreeMap<String, usize> = BTreeMap::new();
        for t in self.tracks.iter().filter(|t| hit(t)) {
            let k = if self.tab == 1 { &t.album } else { &t.artist };
            if !k.is_empty() {
                *m.entry(k.clone()).or_default() += 1;
            }
        }
        m.into_iter()
            .map(|(k, n)| (format!("{k}  ·  {n}"), if self.tab == 1 { Act::Album(k) } else { Act::Artist(k) }))
            .collect()
    }

    fn player(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if ui.icon_button(Icon::Music).clicked() {
                self.lib = true;
            }
            if ui.icon_button(Icon::Search).clicked() {
                self.lib = true;
            }
            ui.caption(&format!("{:02} / {:02}", if self.queue.is_empty() { 0 } else { self.qp + 1 }, self.queue.len()));
        });
        let gap = (ui.available_height() - 330.0).max(0.0);
        ui.space(gap);

        let (title, artist, album, dur) = match self.cur() {
            Some(t) => (t.title.clone(), t.artist.clone(), t.album.clone(), t.secs),
            None => ("Mono".to_string(), String::new(), String::new(), 0.0),
        };
        ui.heading(&title);
        if self.tracks.is_empty() {
            let status = if self.scanning {
                "Looking for music…"
            } else if !self.scanned {
                "Allow access to your music"
            } else {
                "No music found. Put songs in Music or Download."
            };
            ui.secondary(status);
            if !self.scanning && ui.prominent_button(if self.scanned { "Scan again" } else { "Allow access" }).clicked() {
                self.scanned = false;
                self.asked = false;
            }
            return;
        }
        ui.secondary(&artist);
        ui.caption(&album);
        if !self.msg.is_empty() {
            ui.caption(&self.msg);
        }
        ui.space(10.0);

        let pos = self.pos();
        let mut v = self.drag.unwrap_or(if dur > 0.0 { (pos / dur).clamp(0.0, 1.0) } else { 0.0 });
        let r = ui.slider(&mut v, 0.0..=1.0);
        if r.held {
            self.drag = Some(v);
        } else if let Some(d) = self.drag.take() {
            if let Some(s) = &self.sink {
                let _ = s.try_seek(Duration::from_secs_f32(d * dur));
            }
        }
        ui.caption(&format!("{} / {}", clock(self.drag.map_or(pos, |d| d * dur)), clock(dur)));
        ui.space(6.0);

        ui.horizontal_centered(|ui| {
            if ui.add(Button::new("Shuffle").small().selected(self.shuffle)).clicked() {
                self.shuffle = !self.shuffle;
            }
            if ui.add(Button::new("Repeat").small().selected(self.repeat)).clicked() {
                self.repeat = !self.repeat;
            }
        });
        ui.horizontal_centered(|ui| {
            if ui.add(Button::icon_only(Icon::Backward).large()).clicked() {
                if self.pos() > 3.0 { self.play(self.qp) } else { self.step(-1) }
            }
            let icon = if self.playing { Icon::Pause } else { Icon::Play };
            if ui.add(Button::icon_only(icon).large().prominent()).clicked() {
                match (&self.sink, self.loaded.is_some()) {
                    (Some(s), true) => {
                        if self.playing { s.pause() } else { s.play() }
                        self.playing = !self.playing;
                    }
                    _ => self.play(self.qp),
                }
            }
            if ui.add(Button::icon_only(Icon::Forward).large()).clicked() {
                self.step(1);
            }
        });
    }

    fn library(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if ui.icon_button(Icon::ChevronDown).clicked() {
                self.lib = false;
            }
            if self.filter.is_some() && ui.icon_button(Icon::ChevronLeft).clicked() {
                self.filter = None;
            }
        });
        if ui.segmented(&mut self.tab, &["Songs", "Albums", "Artists"]).changed {
            self.filter = None;
        }
        ui.search_field(&mut self.query, "Search songs, albums, artists");
        let items = self.items();
        let (w, rh) = (ui.available_width(), ui.ctx.theme.control_height);
        let mut pick = None;
        ScrollArea::new().id("library").show_rows(ui, rh, items.len(), |ui, range| {
            for i in range {
                if ui.add(Button::new(&items[i].0).plain().width(w)).clicked() {
                    pick = Some(i);
                }
            }
        });
        let Some(i) = pick else { return };
        match &items[i].1 {
            Act::Song(_) => {
                self.queue = items.iter().filter_map(|(_, a)| if let Act::Song(t) = a { Some(*t) } else { None }).collect();
                self.play(i);
                self.lib = false;
            }
            Act::Album(a) => {
                self.filter = Some((1, a.clone()));
                self.query.clear();
            }
            Act::Artist(a) => {
                self.filter = Some((2, a.clone()));
                self.query.clear();
            }
        }
    }
}

impl App for Mono {
    fn setup(&mut self, ctx: &mut Context) {
        ctx.theme.dark = true;
        ctx.theme.accent = Color::WHITE;
        ctx.theme.title_size = 30.0;
        ctx.theme.body_size = 15.0;
        // The surface is rebuilt after the app was in the background.
        self.cover = None;
        self.cover_for = None;
    }

    fn update(&mut self, ctx: &mut Context, _: &FrameInfo) {
        self.tick(ctx);
        let s = ctx.screen;
        let wall = s.expand(64.0);
        ctx.background().fill(wall, 0.0, Color::BLACK);
        if let Some(c) = self.cover {
            ctx.background().image(wall, 0.0, c, rect(0.0, 0.0, 1.0, 1.0), Color::gray(0.5));
        }
        let body = Rect { min: vec2(s.min.x + 24.0, s.min.y + 40.0), max: vec2(s.max.x - 24.0, s.max.y - 28.0) };
        region(ctx, "player", body, |ui| self.player(ui));
        if self.lib {
            let sheet = Rect { min: vec2(s.min.x + 10.0, s.min.y + 36.0), max: vec2(s.max.x - 10.0, s.max.y - 14.0) };
            Panel::new("library", sheet).padding(18.0).show(ctx, |ui| self.library(ui));
        }
    }
}

#[unsafe(no_mangle)]
pub fn android_main(app: winit::platform::android::activity::AndroidApp) {
    let options = Options { title: "Mono".into(), ..Options::default() };
    let _ = rust_glass::run_android(options, Mono::default(), app);
}

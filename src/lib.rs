//! Mono: a black and white music player drawn with rust-glass.
mod android;
mod engine;
mod library;

use engine::{Cmd, Snap};
use library::Track;
use rust_glass::prelude::*;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

static DATA_DIR: OnceLock<PathBuf> = OnceLock::new();

enum Act {
    Song(usize),
    Album(String),
    Artist(String),
    List(usize),
    Add(usize),
}

struct Item {
    label: String,
    act: Act,
    art: Option<usize>,
    remove: bool,
}

type Thumb = (u32, u32, Vec<u8>);

#[derive(Default)]
struct Mono {
    tracks: Vec<Track>,
    by_path: HashMap<String, usize>,
    scan: Arc<Mutex<Option<Vec<Track>>>>,
    scanning: bool,
    scanned: bool,
    asked: bool,
    cover: Option<ImageId>,
    cover_for: Option<PathBuf>,
    thumbs: HashMap<String, ImageId>,
    none: HashSet<String>,
    pending: HashSet<String>,
    thumb_tx: Option<Sender<(String, PathBuf)>>,
    thumb_rx: Arc<Mutex<Vec<(String, Option<Thumb>)>>>,
    lib: bool,
    pick: bool,
    tab: usize,
    query: String,
    filter: Option<(usize, String)>,
    drag: Option<f32>,
    playlists: Vec<(String, Vec<String>)>,
    newname: String,
    crash: Option<String>,
}

fn clock(s: f32) -> String {
    let s = s.max(0.0) as u32;
    format!("{}:{:02}", s / 60, s % 60)
}

/// Shortens long names so a row never runs over its neighbours.
fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max { s.to_string() } else { format!("{}…", s.chars().take(max - 1).collect::<String>().trim_end()) }
}

fn pl_file() -> PathBuf {
    DATA_DIR.get().cloned().unwrap_or_else(|| PathBuf::from(".")).join("playlists.txt")
}

fn crash_file() -> PathBuf {
    DATA_DIR.get().cloned().unwrap_or_else(|| PathBuf::from(".")).join("crash.txt")
}

fn load_playlists() -> Vec<(String, Vec<String>)> {
    let mut v: Vec<(String, Vec<String>)> = Vec::new();
    for l in std::fs::read_to_string(pl_file()).unwrap_or_default().lines() {
        if let Some(n) = l.strip_prefix('#') {
            v.push((n.to_string(), Vec::new()));
        } else if let (Some(p), false) = (v.last_mut(), l.is_empty()) {
            p.1.push(l.to_string());
        }
    }
    v
}

fn art_key(t: &Track) -> String {
    if t.album.is_empty() { t.path.to_string_lossy().into_owned() } else { t.album.clone() }
}

impl Mono {
    fn new() -> Self {
        Self { playlists: load_playlists(), crash: std::fs::read_to_string(crash_file()).ok(), ..Self::default() }
    }

    fn save(&self) {
        let mut s = String::new();
        for (n, t) in &self.playlists {
            s.push_str(&format!("#{n}\n"));
            for p in t {
                s.push_str(&format!("{p}\n"));
            }
        }
        let _ = std::fs::write(pl_file(), s);
    }

    fn thumb(&mut self, ti: usize) -> Option<ImageId> {
        let t = self.tracks.get(ti)?;
        let key = art_key(t);
        if let Some(&id) = self.thumbs.get(&key) {
            return Some(id);
        }
        if !self.none.contains(&key) && self.pending.insert(key.clone()) {
            if let Some(tx) = &self.thumb_tx {
                let _ = tx.send((key, t.path.clone()));
            }
        }
        None
    }

    fn tick(&mut self, ctx: &mut Context, sh: &Snap) {
        engine::get().set_waker(ctx.waker());
        if self.thumb_tx.is_none() {
            let (tx, rx) = channel::<(String, PathBuf)>();
            let (out, waker) = (self.thumb_rx.clone(), ctx.waker());
            std::thread::spawn(move || {
                for (k, p) in rx {
                    let r = library::cover(&p, 64);
                    out.lock().unwrap().push((k, r));
                    if let Some(w) = &waker {
                        w.wake();
                    }
                }
            });
            self.thumb_tx = Some(tx);
        }
        for (k, r) in self.thumb_rx.lock().unwrap().drain(..) {
            self.pending.remove(&k);
            match r {
                Some((w, h, px)) => {
                    self.thumbs.insert(k, ctx.add_image(w, h, px));
                }
                None => {
                    self.none.insert(k);
                }
            }
        }
        if !self.scanned && !self.scanning {
            if android::has_permission() {
                self.scanning = true;
                let (out, waker) = (self.scan.clone(), ctx.waker());
                std::thread::spawn(move || {
                    *out.lock().unwrap() = Some(library::scan());
                    if let Some(w) = waker {
                        w.wake();
                    }
                });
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
            self.by_path = v.iter().enumerate().map(|(i, t)| (t.path.to_string_lossy().into_owned(), i)).collect();
            self.tracks = v;
        }
        if sh.playing {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
        // Wallpaper: the cover of the current song, in grayscale.
        let want = sh.cur.as_ref().map(|t| t.path.clone());
        if want != self.cover_for {
            if let Some(old) = self.cover.take() {
                ctx.remove_image(old);
            }
            if let Some((w, h, px)) = want.as_ref().and_then(|p| library::cover(p, 384)) {
                self.cover = Some(ctx.add_image(w, h, px));
            }
            self.cover_for = want;
        }
    }

    fn song(&self, i: usize, remove: bool) -> Item {
        let t = &self.tracks[i];
        Item { label: format!("{}  ·  {}", clip(&t.title, 22), clip(&t.artist, 12)), act: Act::Song(i), art: Some(i), remove }
    }

    fn items(&self) -> Vec<Item> {
        let q = self.query.to_lowercase();
        let hit = |t: &Track| q.is_empty() || format!("{} {} {}", t.title, t.artist, t.album).to_lowercase().contains(&q);
        let first = |p: &Vec<String>| p.first().and_then(|x| self.by_path.get(x)).copied();
        if self.pick {
            return self
                .playlists
                .iter()
                .enumerate()
                .map(|(i, p)| Item { label: format!("{}  ·  {}", clip(&p.0, 28), p.1.len()), act: Act::Add(i), art: first(&p.1), remove: false })
                .collect();
        }
        if let Some((kind, key)) = &self.filter {
            if *kind == 3 {
                let Some(p) = key.parse::<usize>().ok().and_then(|i| self.playlists.get(i)) else { return vec![] };
                return p.1.iter().filter_map(|x| self.by_path.get(x)).filter(|&&i| hit(&self.tracks[i])).map(|&i| self.song(i, true)).collect();
            }
            let mut v: Vec<usize> = (0..self.tracks.len())
                .filter(|&i| {
                    let t = &self.tracks[i];
                    (if *kind == 1 { &t.album } else { &t.artist }) == key && hit(t)
                })
                .collect();
            if *kind == 1 {
                v.sort_by_key(|&i| self.tracks[i].no);
            }
            return v.into_iter().map(|i| self.song(i, false)).collect();
        }
        match self.tab {
            0 => (0..self.tracks.len()).filter(|&i| hit(&self.tracks[i])).map(|i| self.song(i, false)).collect(),
            3 => self
                .playlists
                .iter()
                .enumerate()
                .filter(|(_, p)| q.is_empty() || p.0.to_lowercase().contains(&q))
                .map(|(i, p)| Item { label: format!("{}  ·  {}", clip(&p.0, 28), p.1.len()), act: Act::List(i), art: first(&p.1), remove: false })
                .collect(),
            tab => {
                let mut m: BTreeMap<String, (usize, usize)> = BTreeMap::new();
                for (i, t) in self.tracks.iter().enumerate().filter(|(_, t)| hit(t)) {
                    let k = if tab == 1 { &t.album } else { &t.artist };
                    if !k.is_empty() {
                        m.entry(k.clone()).or_insert((0, i)).0 += 1;
                    }
                }
                m.into_iter()
                    .map(|(k, (n, i))| Item {
                        label: format!("{}  ·  {n}", clip(&k, 28)),
                        act: if tab == 1 { Act::Album(k) } else { Act::Artist(k) },
                        art: Some(i),
                        remove: false,
                    })
                    .collect()
            }
        }
    }

    fn player(&mut self, ui: &mut Ui, sh: &Snap) {
        let eng = engine::get();
        ui.horizontal(|ui| {
            if ui.icon_button(Icon::Music).clicked() {
                self.lib = true;
            }
            if ui.icon_button(Icon::Search).clicked() {
                self.lib = true;
            }
            ui.caption(&format!("{:02} / {:02}", if sh.qlen == 0 { 0 } else { sh.qp + 1 }, sh.qlen));
        });
        ui.space((ui.available_height() - 400.0).max(0.0));

        let Some(t) = &sh.cur else {
            ui.heading("Mono");
            let status = if self.scanning {
                "Looking for music…"
            } else if !self.scanned {
                "Allow access to your music"
            } else if self.tracks.is_empty() {
                "No music found. Put songs in Music or Download."
            } else {
                "Pick a song, or play everything."
            };
            ui.secondary(status);
            if self.tracks.is_empty() {
                if !self.scanning && ui.prominent_button(if self.scanned { "Scan again" } else { "Allow access" }).clicked() {
                    self.scanned = false;
                    self.asked = false;
                }
            } else {
                ui.horizontal(|ui| {
                    if ui.prominent_button("Play all").clicked() {
                        eng.send(Cmd::Play(self.tracks.clone(), 0));
                    }
                    if ui.button("Shuffle all").clicked() {
                        eng.send(Cmd::Shuffle(true));
                        eng.send(Cmd::Play(self.tracks.clone(), 0));
                    }
                });
            }
            return;
        };
        ui.heading(&clip(&t.title, 60));
        ui.secondary(&t.artist);
        ui.caption(&t.album);
        if !sh.msg.is_empty() {
            ui.caption(&sh.msg);
        }
        ui.space(10.0);

        let mut v = self.drag.unwrap_or(if t.secs > 0.0 { (sh.pos / t.secs).clamp(0.0, 1.0) } else { 0.0 });
        let r = ui.slider(&mut v, 0.0..=1.0);
        if r.held {
            self.drag = Some(v);
        } else if let Some(d) = self.drag.take() {
            eng.send(Cmd::Seek(d * t.secs));
        }
        ui.caption(&format!("{} / {}", clock(self.drag.map_or(sh.pos, |d| d * t.secs)), clock(t.secs)));
        ui.space(6.0);

        ui.horizontal_centered(|ui| {
            if ui.add(Button::new("Shuffle").small().selected(sh.shuffle)).clicked() {
                eng.send(Cmd::Shuffle(!sh.shuffle));
            }
            if ui.add(Button::new("Repeat").small().selected(sh.repeat)).clicked() {
                eng.send(Cmd::Repeat(!sh.repeat));
            }
            if ui.add(Button::new("+ Playlist").small()).clicked() {
                self.pick = true;
                self.lib = true;
            }
        });
        ui.horizontal_centered(|ui| {
            if ui.add(Button::icon_only(Icon::Backward).large()).clicked() {
                eng.send(Cmd::Prev);
            }
            let icon = if sh.playing { Icon::Pause } else { Icon::Play };
            if ui.add(Button::icon_only(icon).large().prominent()).clicked() {
                eng.send(Cmd::Toggle);
            }
            if ui.add(Button::icon_only(Icon::Forward).large()).clicked() {
                eng.send(Cmd::Next);
            }
        });
    }

    fn library(&mut self, ui: &mut Ui, sh: &Snap) {
        ui.horizontal(|ui| {
            if ui.icon_button(Icon::ChevronDown).clicked() {
                self.lib = false;
                self.pick = false;
            }
            if self.filter.is_some() && ui.icon_button(Icon::ChevronLeft).clicked() {
                self.filter = None;
            }
            if let Some((3, key)) = self.filter.clone() {
                if ui.add(Button::new("Delete playlist").small()).clicked() {
                    if let Ok(i) = key.parse::<usize>() {
                        if i < self.playlists.len() {
                            self.playlists.remove(i);
                            self.save();
                        }
                    }
                    self.filter = None;
                }
            }
        });
        if self.pick {
            ui.strong("Add to playlist");
        } else if ui.segmented(&mut self.tab, &["Songs", "Albums", "Artists", "Lists"]).changed {
            self.filter = None;
        }
        if self.pick || (self.tab == 3 && self.filter.is_none()) {
            ui.text_edit(&mut self.newname, "New playlist name");
            if ui.prominent_button("Create playlist").clicked() && !self.newname.trim().is_empty() {
                let mut songs = Vec::new();
                if let (true, Some(t)) = (self.pick, &sh.cur) {
                    songs.push(t.path.to_string_lossy().into_owned());
                }
                self.playlists.push((self.newname.trim().to_string(), songs));
                self.newname.clear();
                self.save();
                if self.pick {
                    self.pick = false;
                    self.lib = false;
                }
            }
        } else {
            ui.search_field(&mut self.query, "Search songs, albums, artists");
        }

        let items = self.items();
        let (w, rh) = (ui.available_width(), ui.ctx.theme.control_height);
        let mut pick: Option<usize> = None;
        let mut remove: Option<usize> = None;
        ScrollArea::new().id("library").show_rows(ui, rh, items.len(), |ui, range| {
            for i in range {
                let it = &items[i];
                ui.horizontal(|ui| {
                    match it.art.and_then(|ti| self.thumb(ti)) {
                        Some(id) => {
                            ui.image(id, vec2(32.0, 32.0), 8.0);
                        }
                        None => {
                            let r = ui.allocate(vec2(32.0, 32.0));
                            ui.painter().fill(r, 8.0, Color::gray(0.16));
                        }
                    }
                    let bw = w - 42.0 - if it.remove { 46.0 } else { 0.0 };
                    if ui.add(Button::new(&it.label).plain().width(bw)).clicked() {
                        pick = Some(i);
                    }
                    if it.remove && ui.icon_button(Icon::Close).clicked() {
                        remove = Some(i);
                    }
                });
            }
        });

        if let (Some(i), Some((3, key))) = (remove, self.filter.clone()) {
            if let (Act::Song(ti), Ok(pi)) = (&items[i].act, key.parse::<usize>()) {
                let path = self.tracks[*ti].path.to_string_lossy().into_owned();
                if let Some(p) = self.playlists.get_mut(pi) {
                    if let Some(pos) = p.1.iter().position(|x| *x == path) {
                        p.1.remove(pos);
                    }
                }
                self.save();
            }
        }
        let Some(i) = pick else { return };
        match &items[i].act {
            Act::Song(_) => {
                let queue: Vec<Track> = items.iter().filter_map(|x| if let Act::Song(t) = x.act { Some(self.tracks[t].clone()) } else { None }).collect();
                engine::get().send(Cmd::Play(queue, i));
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
            Act::List(n) => {
                self.filter = Some((3, n.to_string()));
                self.query.clear();
            }
            Act::Add(n) => {
                if let (Some(t), Some(p)) = (&sh.cur, self.playlists.get_mut(*n)) {
                    let path = t.path.to_string_lossy().into_owned();
                    if !p.1.contains(&path) {
                        p.1.push(path);
                    }
                }
                self.save();
                self.pick = false;
                self.lib = false;
            }
        }
    }
}

impl App for Mono {
    fn setup(&mut self, ctx: &mut Context) {
        ctx.theme.dark = true;
        ctx.theme.accent = Color::gray(0.36);
        ctx.theme.title_size = 30.0;
        ctx.theme.body_size = 15.0;
        // Images belong to the surface, which Android rebuilds after the app was in the background.
        self.cover = None;
        self.cover_for = None;
        self.thumbs.clear();
        self.pending.clear();
    }

    fn update(&mut self, ctx: &mut Context, _: &FrameInfo) {
        if self.crash.is_none() {
            let ok = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.frame(ctx))).is_ok();
            if ok {
                return;
            }
            self.crash = Some(std::fs::read_to_string(crash_file()).unwrap_or_else(|_| "Unknown error".into()));
        }
        // Show the error instead of closing, so it can be reported.
        let s = ctx.screen;
        ctx.background().fill(s.expand(64.0), 0.0, Color::BLACK);
        let sheet = Rect { min: vec2(s.min.x + 16.0, s.min.y + 48.0), max: vec2(s.max.x - 16.0, s.max.y - 24.0) };
        let text = self.crash.clone().unwrap_or_default();
        let mut dismiss = false;
        Panel::new("crash", sheet).padding(18.0).show(ctx, |ui| {
            ui.heading("Mono hit an error");
            ui.secondary("Please send a screenshot of this.");
            ui.caption(&text);
            dismiss = ui.prominent_button("Dismiss").clicked();
        });
        if dismiss {
            let _ = std::fs::remove_file(crash_file());
            self.crash = None;
            self.lib = false;
        }
    }
}

impl Mono {
    fn frame(&mut self, ctx: &mut Context) {
        let sh = engine::get().snap();
        self.tick(ctx, &sh);
        let s = ctx.screen;
        let wall = s.expand(64.0);
        ctx.background().fill(wall, 0.0, Color::BLACK);
        if let Some(c) = self.cover {
            ctx.background().image(wall, 0.0, c, rect(0.0, 0.0, 1.0, 1.0), Color::gray(0.5));
        }
        let body = Rect { min: vec2(s.min.x + 24.0, s.min.y + 40.0), max: vec2(s.max.x - 24.0, s.max.y - 28.0) };
        region(ctx, "player", body, |ui| self.player(ui, &sh));
        if self.lib {
            let sheet = Rect { min: vec2(s.min.x + 10.0, s.min.y + 36.0), max: vec2(s.max.x - 10.0, s.max.y - 14.0) };
            Panel::new("library", sheet).padding(18.0).show(ctx, |ui| self.library(ui, &sh));
        }
    }
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub fn android_main(app: winit::platform::android::activity::AndroidApp) {
    android::set_activity(app.activity_as_ptr());
    if let Some(p) = app.internal_data_path() {
        let _ = DATA_DIR.set(p);
    }
    std::panic::set_hook(Box::new(|info| {
        let _ = std::fs::write(crash_file(), info.to_string());
    }));
    let options = Options { title: "Mono".into(), ..Options::default() };
    if let Err(e) = rust_glass::run_android(options, Mono::new(), app) {
        let _ = std::fs::write(crash_file(), format!("Startup error: {e}"));
    }
}

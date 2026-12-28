//! The window: the list of PCs, adding one, settings.

use std::{
    path::PathBuf,
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};

use anyhow::Result;
use eframe::egui::{
    self, Align, Align2, Button, Color32, CornerRadius, CursorIcon, FontData, FontDefinitions, FontFamily, FontId, Frame, Layout, Margin, Pos2, Rect, Response,
    RichText, ScrollArea, Sense, Shape, Stroke, StrokeKind, Ui, ViewportBuilder, vec2,
};
use serde::{Deserialize, Serialize};

use crate::{
    files::Side,
    files_ui::Files,
    ipc::{self, Op},
    node::{Opened, PeerView, Status, View},
    os,
};

const BOLD: &str = "bold";
/// Stands in place of a PC: the window only asks about a new version.
pub const ASK: &str = "ask";
/// The same with a PC that wants to get in; its id follows.
pub const KNOCK: &str = "knock:";

fn small(id: &str) -> bool {
    id == ASK || id.starts_with(KNOCK)
}

#[derive(Clone, Copy)]
pub struct Look {
    pub bg: Color32,
    pub sf: Color32,
    pub ln: Color32,
    pub tx: Color32,
    pub mu: Color32,
    pub ac: Color32,
    pub on: Color32,
    pub sel: Color32,
    pub ok: Color32,
    pub sl: Color32,
    pub dg: Color32,
}

pub const fn c(h: u32) -> Color32 {
    Color32::from_rgb((h >> 16) as u8, (h >> 8) as u8, h as u8)
}

const LIGHT: Look = Look { bg: c(0xebeff5), sf: c(0xffffff), ln: c(0xd3dae4), tx: c(0x17202c), mu: c(0x566273), ac: c(0x0f56c4), on: c(0xffffff), sel: c(0xd6e4fa), ok: c(0x1b7040), sl: c(0x855400), dg: c(0xb3202a) };
const DARK: Look = Look { bg: c(0x14171c), sf: c(0x1c2026), ln: c(0x343b45), tx: c(0xe7ebf0), mu: c(0xa3aebc), ac: c(0x8db5ff), on: c(0x0a1a36), sel: c(0x29416c), ok: c(0x67d095), sl: c(0xe8b860), dg: c(0xff9a94) };

/// This user's choices for the window.
#[derive(Clone, Serialize, Deserialize)]
struct Prefs {
    en: bool,
    dark: bool,
}

impl Prefs {
    fn file() -> PathBuf {
        std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Nremote").join("window.json")
    }
    fn load() -> Self {
        std::fs::read(Self::file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Self { en: false, dark: false })
    }
    fn save(&self) {
        let f = Self::file();
        let _ = std::fs::create_dir_all(f.parent().unwrap());
        let _ = std::fs::write(f, serde_json::to_vec(self).unwrap_or_default());
    }
}

#[cfg(windows)]
pub fn english() -> bool {
    Prefs::load().en
}

#[derive(PartialEq, Clone, Copy)]
enum Screen {
    List,
    Add,
    Settings,
    Files,
}

enum Done {
    Peeked(Result<String>),
    Added(Result<String>),
    Opened(Result<()>),
    /// Whether the PC being opened has a PIN.
    HasPin(String, bool),
    Pin(PinFor, String, Result<String>),
}

#[derive(Clone, PartialEq)]
enum PinFor {
    /// To change who may get in here.
    Unlock,
    /// A new one for this PC.
    New,
    /// To get into another one: its id and name.
    Enter(String, String),
}

struct App {
    prefs: Prefs,
    screen: Screen,
    view: Arc<Mutex<Option<View>>>,
    demo: bool,
    /// A window with nothing but one PC's files.
    only_files: Option<String>,
    /// Only the question about this new version.
    ask: Option<String>,
    /// Only the question whether this PC may get in: (id, name, since when).
    knock: Option<(String, String, std::time::Instant)>,
    /// The small question for a PIN: what for, what is typed, what was wrong.
    pin_box: Option<(PinFor, String, &'static str)>,
    /// This PC's PIN, typed; forgotten when the settings are left.
    pin: Option<String>,
    has_pin: Option<(String, bool)>,
    refused: Option<String>,
    /// The X hides the window near the clock.
    tray: bool,
    way: usize,
    /// To open again, now that the PIN was right.
    enter: Option<(String, String)>,
    frames: u32,
    /// Why the service doesn't answer, and since when.
    silent: Arc<Mutex<Option<(std::time::Instant, String)>>>,
    code: String,
    /// The PC behind the code, waiting for a yes.
    found: Option<String>,
    busy: bool,
    error: Option<&'static str>,
    opening: Option<(String, std::time::Instant)>,
    removing: Option<PeerView>,
    /// Which PC gets a new name (no id: this one), and the name so far.
    renaming: Option<(String, String)>,
    /// Open file screens; a copy goes on while another screen is shown.
    files: Vec<Files>,
    remove_width: f32,
    current: String,
    closing: bool,
    tx: mpsc::Sender<Done>,
    rx: mpsc::Receiver<Done>,
}

fn call<T: serde::de::DeserializeOwned>(op: Op) -> Result<T> {
    ipc::call(&os::data_dir(), ipc::PORT, op)
}

/// Ways to draw the window, best first: the graphics card, Windows' own
/// software drawing (works without any driver), then OpenGL.
const WAYS: usize = 3;

fn note_file() -> PathBuf {
    Prefs::file().with_file_name("graphics.txt")
}

fn note(s: &str) {
    let f = note_file();
    let _ = std::fs::create_dir_all(f.parent().unwrap());
    let _ = std::fs::write(f, s);
}

/// The way that worked last time; the next one if the last try never got to
/// show anything (a crash in a graphics driver ends the program without a word).
fn first_way(note: &str) -> usize {
    let mut w = note.split_whitespace();
    match (w.next().and_then(|n| n.parse::<usize>().ok()), w.next()) {
        (Some(n), Some("ok")) => n % WAYS,
        (Some(n), _) => (n + 1) % WAYS,
        _ => 0,
    }
}

/// The main window; with `files`, only the files of that PC (id, name).
pub fn run(demo: Option<String>, files: Option<(String, String)>, hidden: bool) -> Result<()> {
    if let Some((id, name)) = &files {
        if os::show_window(&title(id, name, Prefs::load().en)) {
            return Ok(());
        }
    }
    #[cfg(windows)]
    if demo.is_none() && files.is_none() && std::env::var_os("NREMOTE_TRIED").is_none() && crate::tray::already_there(hidden) {
        return Ok(());
    }
    let forced = std::env::var("NREMOTE_WAY").ok().and_then(|n| n.parse::<usize>().ok());
    let way = forced.unwrap_or_else(|| first_way(&std::fs::read_to_string(note_file()).unwrap_or_default())) % WAYS;
    let tried: usize = std::env::var("NREMOTE_TRIED").ok().and_then(|n| n.parse().ok()).unwrap_or(0);
    // Hidden, it draws nothing: that would look like a crash.
    if !hidden {
        note(&format!("{way} started"));
    }
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| window(demo, files, hidden, way)));
    let e = match r {
        Ok(Ok(())) => return Ok(()),
        Ok(Err(e)) => format!("{e:#}"),
        Err(p) => p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_else(|| "panic".into()),
    };
    // A window system can only be started once in a program, so a new one goes on.
    if tried + 1 < WAYS {
        std::process::Command::new(std::env::current_exe()?)
            .args(std::env::args_os().skip(1))
            .env("NREMOTE_WAY", ((way + 1) % WAYS).to_string())
            .env("NREMOTE_TRIED", (tried + 1).to_string())
            .spawn()?;
        return Ok(());
    }
    os::message(&format!("Fereastra Nremote nu s-a putut deschide.\nThe Nremote window couldn't open.\n\n{e}"));
    anyhow::bail!("{e}")
}

fn title(id: &str, name: &str, en: bool) -> String {
    if id == ASK {
        return if en { "Nremote - new version" } else { "Nremote - versiune nouă" }.into();
    }
    if id.starts_with(KNOCK) {
        return if en { format!("Nremote - {name} wants to connect") } else { format!("Nremote - {name} vrea să se conecteze") };
    }
    format!("{name} - {}", if en { "Files" } else { "Fișiere" })
}

fn window(demo: Option<String>, files: Option<(String, String)>, hidden: bool, way: usize) -> Result<()> {
    let title = files.as_ref().map_or("Nremote".into(), |f| title(&f.0, &f.1, Prefs::load().en));
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../icon.png"))?;
    #[allow(unused_mut)]
    let mut o = eframe::NativeOptions {
        viewport: ViewportBuilder::default().with_title(&title).with_inner_size([1100.0, 700.0]).with_min_inner_size([520.0, 420.0]).with_icon(icon).with_visible(!hidden),
        ..Default::default()
    };
    if files.as_ref().is_some_and(|f| small(&f.0)) || demo.as_ref().is_some_and(|d| d.contains(ASK) || d.contains("knock")) {
        o.viewport = o.viewport.with_inner_size([400.0, 158.0]).with_min_inner_size([400.0, 158.0]).with_resizable(false).with_maximize_button(false).with_minimize_button(false).with_always_on_top();
        o.centered = true;
    }
    #[cfg(windows)]
    if way == 2 {
        o.renderer = eframe::Renderer::Glow;
    } else {
        use eframe::{egui_wgpu::WgpuSetup, wgpu};
        o.renderer = eframe::Renderer::Wgpu;
        if let WgpuSetup::CreateNew(c) = &mut o.wgpu_options.wgpu_setup {
            c.instance_descriptor.backends = wgpu::Backends::DX12;
            c.power_preference = wgpu::PowerPreference::LowPower;
            if way == 1 {
                c.native_adapter_selector = Some(Arc::new(|all, _| {
                    all.iter().find(|a| a.get_info().device_type == wgpu::DeviceType::Cpu).cloned().ok_or_else(|| "no software drawing".into())
                }));
            }
        }
    }
    eframe::run_native("Nremote", o, Box::new(move |cc| Ok(Box::new(App::new(cc, demo, files, hidden, way))))).map_err(|e| anyhow::anyhow!("{e}"))
}

impl App {
    fn new(cc: &eframe::CreationContext, demo: Option<String>, files: Option<(String, String)>, hidden: bool, way: usize) -> Self {
        fonts(&cc.egui_ctx);
        let view = Arc::new(Mutex::new(None));
        let (tx, rx) = mpsc::channel();
        let mut a = Self { prefs: Prefs::load(), screen: Screen::List, view: view.clone(), demo: demo.is_some(), only_files: None, ask: None, knock: None, pin_box: None, pin: None, has_pin: None, refused: None, tray: false, way, enter: None, frames: 0, silent: Default::default(), code: String::new(), found: None, busy: false, error: None, opening: None, removing: None, renaming: None, files: vec![], remove_width: 80.0, current: String::new(), closing: false, tx, rx };
        if let Some(d) = demo {
            a.set_demo(&d);
            if d.contains("ask") {
                a.ask = Some("0.3.40".into());
                if let Some(v) = a.view.lock().unwrap().as_mut() {
                    v.update_state = "ready".into();
                }
            }
            if d.contains("knock") {
                a.knock = Some(("x".into(), "LIVING".into(), std::time::Instant::now()));
            }
            if d.contains("files") {
                a.show_files(&cc.egui_ctx, "x", "AIO garaj");
                a.only_files = Some("AIO garaj".into());
            }
        } else {
            if let Some((_, version)) = files.as_ref().filter(|f| f.0 == ASK) {
                a.ask = Some(version.clone());
            } else if let Some((id, name)) = files.as_ref().filter(|f| f.0.starts_with(KNOCK)) {
                a.knock = Some((id[KNOCK.len()..].into(), name.clone(), std::time::Instant::now()));
            } else if let Some((id, name)) = files {
                // This PC's own name, for the left panel.
                *view.lock().unwrap() = call(Op::View { quiet: false }).ok();
                a.show_files(&cc.egui_ctx, &id, &name);
                a.only_files = Some(name);
            }
            #[cfg(windows)]
            if a.only_files.is_none() && a.ask.is_none() && a.knock.is_none() {
                use eframe::wgpu::rwh::{HasWindowHandle, RawWindowHandle};
                if let Ok(RawWindowHandle::Win32(h)) = cc.window_handle().map(|h| h.as_raw()) {
                    crate::tray::start(h.hwnd.get(), hidden);
                    a.tray = true;
                }
            }
            let _ = hidden;
            let ask = a.ask.is_some() || a.knock.is_some();
            let main = a.only_files.is_none() && !ask;
            #[cfg(windows)]
            let (mut asked, mut knocked) = (false, vec![]);
            let (ctx, silent) = (cc.egui_ctx.clone(), a.silent.clone());
            std::thread::spawn(move || {
                loop {
                    #[cfg(windows)]
                    let quiet = ask || main && crate::tray::hidden();
                    #[cfg(not(windows))]
                    let quiet = !main;
                    let v: Result<View> = call(Op::View { quiet });
                    if let (true, Ok(v)) = (main, &v) {
                        // The installer would close this program anyway; it comes back the way it was.
                        if v.update_state == "installing" {
                            os::reopen_after_update(quiet);
                            #[cfg(windows)]
                            crate::tray::leave();
                        }
                        #[cfg(windows)]
                        {
                            crate::tray::guests(&v.guests);
                            if v.update_ask && !asked {
                                if let (Ok(exe), Some(n)) = (std::env::current_exe(), &v.update) {
                                    let _ = std::process::Command::new(exe).args([ASK, n]).spawn();
                                }
                            }
                            asked = v.update_ask;
                            for (id, name) in v.knocks.iter().filter(|k| !knocked.contains(*k)) {
                                if let Ok(exe) = std::env::current_exe() {
                                    let _ = std::process::Command::new(exe).args(["knock", id, name]).spawn();
                                }
                            }
                            knocked = v.knocks.clone();
                        }
                    }
                    // Still running, it would keep the installer from replacing the program.
                    if ask && v.as_ref().is_ok_and(|v| v.update_state == "installing") {
                        std::thread::sleep(Duration::from_millis(1200));
                        std::process::exit(0);
                    }
                    let mut s = silent.lock().unwrap();
                    *s = v.as_ref().err().map(|e| (s.as_ref().map_or_else(std::time::Instant::now, |s| s.0), format!("{e:#}")));
                    drop(s);
                    *view.lock().unwrap() = v.ok();
                    ctx.request_repaint();
                    std::thread::sleep(Duration::from_millis(900));
                }
            });
        }
        a
    }

    fn set_demo(&mut self, d: &str) {
        let p = |name: &str, status| PeerView { id: name.into(), name: name.into(), status, relay: false, phone: false };
        let alone = d.contains("alone");
        self.prefs = Prefs { en: d.contains("en"), dark: d.contains("dark") };
        self.screen = if d.contains("add") { Screen::Add } else if d.contains("set") { Screen::Settings } else { Screen::List };
        self.found = d.contains("found").then(|| "PC-SERVICIU".into());
        *self.view.lock().unwrap() = Some(View {
            name: "PC-ACASA".into(),
            code: alone.then(|| "K7QMR-2XPFH".into()),
            code_left: 23 * 3600,
            peers: if alone { vec![] } else { vec![p("AIO-GARAJ", Status::Sleep), p("LAPTOP-1", Status::On), p("LAPTOP-2", Status::Waking), p("LAPTOP-3", Status::Off), p("PC-SERVICIU", Status::On)] },
            stay: true,
            asks: d.contains("door"),
            has_pin: d.contains("pin"),
            always: if d.contains("door") { vec!["LAPTOP-1".into()] } else { vec![] },
            knocks: vec![],
            version: crate::update::VERSION.into(),
            update: None,
            update_ask: false,
            guests: if d.contains("guest") { vec!["LAPTOP-1".into()] } else { vec![] },
            update_state: if d.contains("checking") { "checking" } else { "latest" }.into(),
        });
    }

    fn t(&self, ro: &'static str, en: &'static str) -> &'static str {
        if self.prefs.en { en } else { ro }
    }

    fn job(&self, ctx: &egui::Context, f: impl FnOnce() -> Done + Send + 'static) {
        if self.demo {
            return;
        }
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(f());
            ctx.request_repaint();
        });
    }

    fn fire(&self, op: Op) {
        if !self.demo {
            std::thread::spawn(move || call::<serde_json::Value>(op));
        }
    }

    fn go(&mut self, s: Screen) {
        self.screen = s;
        self.error = None;
        self.found = None;
        self.code.clear();
        self.pin = None;
        self.pin_box = None;
    }

    fn show_files(&mut self, ctx: &egui::Context, id: &str, name: &str) {
        self.current = id.into();
        self.go(Screen::Files);
        if !self.files.iter().any(|f| f.id == id) {
            let here = self.view.lock().unwrap().as_ref().map(|v| v.name.clone()).unwrap_or_default();
            let to = id.to_string();
            let far = Side::There(Arc::new(move || ipc::files(&os::data_dir(), ipc::PORT, &to)));
            self.files.push(Files::new(ctx, id, [here, name.into()], far, self.demo));
        }
    }

    /// The small window: a new version, now or later.
    fn question(&mut self, ui: &mut Ui, l: &Look, version: &str) {
        let ctx = ui.ctx().clone();
        let state = self.view.lock().unwrap().as_ref().map(|v| v.update_state.clone());
        // Settled elsewhere: from the settings, or there is nothing new any more.
        if state.as_deref() == Some("latest") {
            return ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        let mut later = ctx.input(|i| i.viewport().close_requested() || i.key_pressed(egui::Key::Escape)) && !self.busy;
        egui::CentralPanel::default().frame(Frame::new().fill(l.sf).inner_margin(Margin::same(24))).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.label(RichText::new(self.t("Versiune nouă", "New version")).font(bold(20.0)).color(l.tx));
            ui.add_space(8.0);
            let failed = state.as_deref() == Some("error");
            if failed {
                self.busy = false;
            }
            let s = if failed {
                self.t("Nu a mers. Încerci din nou?", "It didn't work. Try again?").to_string()
            } else if self.busy {
                self.t("Se instalează...", "Installing...").to_string()
            } else {
                format!("{} {version}?", self.t("Actualizezi Nremote la", "Update Nremote to"))
            };
            ui.label(RichText::new(s).font(text(15.0)).color(l.mu));
            ui.with_layout(Layout::bottom_up(Align::Max), |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if button(ui, l, self.t("Actualizează", "Update"), Kind::Main, !self.busy).clicked() {
                        self.busy = true;
                        self.fire(Op::Update);
                    }
                    later |= button(ui, l, self.t("Mai târziu", "Later"), Kind::Plain, !self.busy).clicked();
                });
            });
        });
        if later && !self.closing {
            self.closing = true;
            if !self.demo {
                let _ = call::<serde_json::Value>(Op::Later);
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    /// The small window on a PC that asks first. Only a click on "Da" lets anyone in.
    fn door(&mut self, ui: &mut Ui, l: &Look, id: &str, name: &str, since: std::time::Instant) {
        const WAIT: u64 = 35;
        let ctx = ui.ctx().clone();
        let left = WAIT.saturating_sub(since.elapsed().as_secs());
        ctx.request_repaint_after(Duration::from_millis(500));
        // Answered elsewhere, or the other PC gave up.
        let gone = !self.demo && since.elapsed() > Duration::from_secs(3) && self.view.lock().unwrap().as_ref().is_some_and(|v| !v.knocks.iter().any(|k| k.0 == id));
        if gone {
            return ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        let mut always = false;
        let mut answer = (left == 0 || ctx.input(|i| i.viewport().close_requested() || i.key_pressed(egui::Key::Escape))).then_some(false);
        egui::CentralPanel::default().frame(Frame::new().fill(l.sf).inner_margin(Margin::same(24))).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let s = if self.prefs.en { format!("{name} wants to connect") } else { format!("{name} vrea să se conecteze") };
            ui.add(egui::Label::new(RichText::new(s).font(bold(20.0)).color(l.tx)).truncate());
            ui.add_space(8.0);
            ui.label(RichText::new(self.t("Va vedea ecranul și fișierele acestui PC.", "It will see this PC's screen and files.")).font(text(15.0)).color(l.mu));
            ui.with_layout(Layout::bottom_up(Align::Max), |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    // Not in the first moment: a click meant for something else could land here.
                    let ready = since.elapsed() > Duration::from_millis(700);
                    if button(ui, l, self.t("Da", "Yes"), Kind::Main, ready).clicked() {
                        answer = Some(true);
                    }
                    // Once and for all; with a PIN on this PC that is done in the settings.
                    let v = self.view.lock().unwrap().as_ref().is_some_and(|v| !v.has_pin && v.guests.is_empty());
                    if v && button(ui, l, self.t("Mereu", "Always"), Kind::Plain, ready).clicked() {
                        answer = Some(true);
                        always = true;
                    }
                    if button(ui, l, &format!("{} ({left})", self.t("Nu", "No")), Kind::Plain, true).clicked() {
                        answer = Some(false);
                    }
                });
            });
        });
        if let (Some(yes), false) = (answer, self.closing) {
            self.closing = true;
            if !self.demo {
                let _ = call::<serde_json::Value>(Op::Knock { id: id.into(), yes, always });
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn results(&mut self) {
        while let Ok(d) = self.rx.try_recv() {
            self.busy = false;
            let mut code_error = |e: anyhow::Error| {
                let e = format!("{e:#}");
                self.error = Some(if e.contains("code") { "code" } else { "net" });
            };
            match d {
                Done::Peeked(Ok(n)) => self.found = Some(n),
                Done::Added(Ok(_)) => self.go(Screen::List),
                Done::Peeked(Err(e)) => code_error(e),
                Done::Added(Err(e)) => {
                    code_error(e);
                    self.found = None;
                }
                Done::Opened(r) => {
                    let id = self.opening.take().map(|o| o.0);
                    if r.is_ok() && matches!(self.pin_box, Some((PinFor::Enter(..), ..))) {
                        self.pin_box = None;
                    }
                    self.refused = id;
                    self.error = r.err().map(|e| if format!("{e:#}").contains("refused") { "refused" } else { "open" });
                }
                Done::HasPin(id, has) => self.has_pin = Some((id, has)),
                Done::Pin(what, typed, r) => {
                    let e = match r {
                        Ok(a) if a == "no" => "no",
                        Ok(a) if a == "wait" => "wait",
                        Ok(_) => "",
                        Err(e) => match format!("{e:#}") {
                            e if e.contains("pin: wrong") => "no",
                            e if e.contains("pin: wait") => "wait",
                            e if e.contains("connected") => "guest",
                            _ => "net",
                        },
                    };
                    if !e.is_empty() {
                        if let Some(b) = self.pin_box.as_mut() {
                            (b.1, b.2) = (String::new(), e);
                        }
                        continue;
                    }
                    self.pin_box = None;
                    match what {
                        PinFor::Unlock | PinFor::New => self.pin = Some(typed),
                        // Still waiting there: that goes on by itself now.
                        PinFor::Enter(id, name) => self.enter = (self.opening.is_none()).then_some((id, name)),
                    }
                }
            }
        }
    }
}

fn fonts(ctx: &egui::Context) {
    let mut f = FontDefinitions::default();
    let base = f.families[&FontFamily::Proportional].clone();
    let dir = PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into())).join("Fonts");
    let mut put = |name: &str, files: [&str; 2], fam: FontFamily| {
        let mut list = base.clone();
        // On other systems (only for checks) a font with the same letters.
        if let Some(b) = files.iter().find_map(|x| std::fs::read(dir.join(x)).or_else(|_| std::fs::read(x)).ok()) {
            f.font_data.insert(name.into(), Arc::new(FontData::from_owned(b)));
            list.insert(0, name.into());
        }
        f.families.insert(fam, list);
    };
    put("ui", ["segoeui.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"], FontFamily::Proportional);
    put("uib", ["seguisb.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf"], FontFamily::Name(BOLD.into()));
    put("mono", ["consolab.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Bold.ttf"], FontFamily::Monospace);
    ctx.set_fonts(f);
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BOLD.into()))
}

pub fn text(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn card(l: &Look) -> Frame {
    Frame::new().fill(l.sf).stroke(Stroke::new(1.0, l.ln)).corner_radius(CornerRadius::same(10))
}

#[derive(PartialEq)]
pub enum Kind {
    Main,
    Plain,
    Quiet,
    Danger,
}

pub fn button(ui: &mut Ui, l: &Look, label: &str, kind: Kind, enabled: bool) -> Response {
    let (fill, edge, col) = match kind {
        Kind::Main => (l.ac, l.ac, l.on),
        Kind::Plain => (l.sf, l.ln, l.tx),
        Kind::Quiet => (Color32::TRANSPARENT, Color32::TRANSPARENT, l.tx),
        Kind::Danger => (Color32::TRANSPARENT, Color32::TRANSPARENT, l.dg),
    };
    let font = if kind == Kind::Main { bold(14.5) } else { text(14.5) };
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = vec2(16.0, 9.0);
        let v = &mut ui.visuals_mut().widgets;
        v.hovered.expansion = 0.0;
        v.active.expansion = 0.0;
        let b = Button::new(RichText::new(label).font(font).color(col)).fill(fill).stroke(Stroke::new(1.0, edge)).corner_radius(CornerRadius::same(7)).min_size(vec2(0.0, 38.0));
        let r = ui.add_enabled(enabled, b);
        if r.hovered() && enabled {
            let s = if kind == Kind::Main { l.tx } else { l.mu };
            ui.painter().rect_stroke(r.rect, CornerRadius::same(7), Stroke::new(1.0, s), StrokeKind::Inside);
        }
        r.on_hover_cursor(CursorIcon::PointingHand)
    })
    .inner
}

fn switch(ui: &mut Ui, l: &Look, on: bool, name: &str) -> Response {
    let (rect, mut r) = ui.allocate_exact_size(vec2(44.0, 24.0), Sense::click());
    r.widget_info(|| egui::WidgetInfo::selected(egui::accesskit::Role::CheckBox, true, on, name));
    let k = ui.ctx().animate_bool(r.id, on);
    let p = ui.painter();
    p.rect(rect, CornerRadius::same(12), if on { l.ac } else { l.bg }, Stroke::new(1.0, if on { l.ac } else { l.mu }), StrokeKind::Inside);
    p.circle_filled(Pos2::new(egui::lerp(rect.left() + 12.0..=rect.right() - 12.0, k), rect.center().y), 8.0, if on { l.on } else { l.mu });
    if r.has_focus() {
        p.rect_stroke(rect.expand(3.0), CornerRadius::same(15), Stroke::new(1.5, l.ac), StrokeKind::Outside);
    }
    if r.clicked() {
        r.mark_changed();
    }
    r.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn field(ui: &mut Ui, l: &Look, s: &mut String, max: usize) -> Response {
    ui.add(egui::TextEdit::singleline(s).font(text(16.0)).char_limit(max).margin(Margin::symmetric(12, 10)).text_color(l.tx).background_color(l.bg).desired_width(f32::INFINITY))
}

/// Two choices side by side; returns the one clicked.
fn choice(ui: &mut Ui, l: &Look, names: [&str; 2], cur: usize) -> Option<usize> {
    let mut hit = None;
    ui.spacing_mut().item_spacing.x = 0.0;
    // Right to left, like the row it sits in.
    for i in [1, 0] {
        let on = i == cur;
        let cr = if i == 0 { CornerRadius { nw: 7, sw: 7, ..CornerRadius::ZERO } } else { CornerRadius { ne: 7, se: 7, ..CornerRadius::ZERO } };
        ui.spacing_mut().button_padding = vec2(16.0, 7.0);
        let b = Button::new(RichText::new(names[i]).font(if on { bold(14.0) } else { text(14.0) }).color(l.tx)).fill(if on { l.sel } else { l.sf }).stroke(Stroke::new(1.0, if on { l.ac } else { l.ln })).corner_radius(cr).min_size(vec2(0.0, 36.0));
        if ui.add(b).on_hover_cursor(CursorIcon::PointingHand).clicked() {
            hit = Some(i);
        }
    }
    hit
}

fn logo(ui: &mut Ui, l: &Look) {
    let (r, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
    let at = |x: f32, y: f32| r.min + vec2(x, y) * (28.0 / 26.0);
    let s = Stroke::new(2.0, l.ac);
    let p = ui.painter();
    p.rect_stroke(Rect::from_min_max(at(2.0, 4.0), at(24.0, 19.0)), CornerRadius::same(2), s, StrokeKind::Middle);
    p.add(Shape::line(vec![at(9.0, 15.0), at(9.0, 8.0), at(17.0, 15.0), at(17.0, 8.0)], s));
    p.line_segment([at(9.0, 23.0), at(17.0, 23.0)], s);
}

/// A row of a card: name on the left, control on the right, thin line below.
fn row(ui: &mut Ui, l: &Look, last: bool, label: &str, add: impl FnOnce(&mut Ui)) {
    let w = ui.available_width();
    let r = ui.allocate_ui_with_layout(vec2(w, 54.0), Layout::left_to_right(Align::Center), |ui| {
        ui.set_min_size(vec2(w, 54.0));
        ui.add_space(20.0);
        ui.label(RichText::new(label).font(text(15.0)).color(l.tx));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(16.0);
            add(ui);
        });
    });
    if !last {
        ui.painter().hline(r.response.rect.x_range(), r.response.rect.bottom(), Stroke::new(1.0, l.ln));
    }
}

fn centered(ui: &mut Ui, max: f32, add: impl FnOnce(&mut Ui)) {
    let w = ui.available_width();
    let inner = (w - 32.0).min(max);
    ui.add_space(24.0);
    ui.horizontal(|ui| {
        ui.add_space((w - inner) / 2.0);
        ui.vertical(|ui| {
            ui.set_width(inner);
            ui.spacing_mut().item_spacing.y = 0.0;
            add(ui);
        });
    });
    ui.add_space(24.0);
}

impl App {
    fn header(&mut self, ui: &mut Ui, l: &Look) {
        let title = match self.screen {
            Screen::List => "Nremote",
            Screen::Add => self.t("Adaugă PC", "Add PC"),
            Screen::Settings => self.t("Setări", "Settings"),
            Screen::Files => self.t("Fișiere", "Files"),
        };
        ui.horizontal(|ui| {
            ui.set_min_height(44.0);
            ui.add_space(16.0);
            logo(ui, l);
            ui.label(RichText::new(self.only_files.as_deref().unwrap_or(title)).font(bold(18.0)).color(l.tx));
            if self.only_files.is_some() {
                return;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(12.0);
                if self.screen == Screen::List {
                    if button(ui, l, self.t("Setări", "Settings"), Kind::Quiet, true).clicked() {
                        self.go(Screen::Settings);
                    }
                    if button(ui, l, self.t("+  Adaugă PC", "+  Add PC"), Kind::Quiet, true).clicked() {
                        self.go(Screen::Add);
                    }
                } else if button(ui, l, self.t("Înapoi", "Back"), Kind::Plain, true).clicked() || self.screen != Screen::Files && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    self.go(Screen::List);
                }
            });
        });
    }

    fn list(&mut self, ui: &mut Ui, l: &Look, v: &View) {
        if v.peers.is_empty() {
            // Nothing to show yet: the next step is the code.
            return self.add(ui, l, v);
        }
        centered(ui, 860.0, |ui| {
            card(l).show(ui, |ui| {
                self.pc(ui, l, None, v.name.as_str(), false);
                for (i, p) in v.peers.iter().enumerate() {
                    self.pc(ui, l, Some(p), &p.name, i + 1 == v.peers.len());
                }
            });
            if let Some(p) = self.opening.as_ref().filter(|o| o.1.elapsed() > Duration::from_secs(2)).and_then(|o| v.peers.iter().find(|p| p.id == o.0)) {
                ui.add_space(14.0);
                ui.label(RichText::new(format!("{} {}...", self.t("Se așteaptă răspuns de la", "Waiting for an answer from"), p.name)).font(text(14.5)).color(l.mu));
                if self.has_pin.as_ref().is_none_or(|h| h.0 != p.id) {
                    let id = p.id.clone();
                    self.has_pin = Some((id.clone(), false));
                    self.job(ui.ctx(), move || {
                        let has = call::<String>(Op::Pin { id: id.clone(), pin: String::new() }).is_ok_and(|a| a == "has");
                        Done::HasPin(id, has)
                    });
                }
                self.pin_button(ui, l, p);
            }
            if self.error == Some("refused") {
                ui.add_space(14.0);
                ui.label(RichText::new(self.t("Nu ai primit permisiunea.", "You weren't allowed in.")).font(text(14.5)).color(l.dg));
                if let Some(p) = v.peers.iter().find(|p| Some(&p.id) == self.refused.as_ref()) {
                    self.pin_button(ui, l, p);
                }
            }
            if let Some((id, name)) = self.enter.take() {
                self.start(ui.ctx(), id, name);
            }
            // Once the PC shows as gone, its row says it better.
            if self.error == Some("open") && v.peers.iter().any(|p| p.status == Status::On && !p.phone) {
                ui.add_space(14.0);
                ui.label(RichText::new(self.t("Nu s-a putut deschide. Mai încearcă o dată.", "Couldn't open it. Try again.")).font(text(14.5)).color(l.dg));
            }
        });
    }

    fn start(&mut self, ctx: &egui::Context, id: String, name: String) {
        self.opening = Some((id.clone(), std::time::Instant::now()));
        (self.error, self.has_pin, self.refused) = (None, None, None);
        self.job(ctx, move || Done::Opened(open(id, name)));
    }

    /// For who knows the PIN of that PC and doesn't want to wait for its yes.
    fn pin_button(&mut self, ui: &mut Ui, l: &Look, p: &PeerView) {
        if self.has_pin.as_ref().is_some_and(|h| h.0 == p.id && h.1) {
            ui.add_space(10.0);
            if button(ui, l, self.t("Scrie PIN-ul", "Type the PIN"), Kind::Plain, true).clicked() {
                self.pin_box = Some((PinFor::Enter(p.id.clone(), p.name.clone()), String::new(), ""));
            }
        }
    }

    fn pin_modal(&mut self, ctx: &egui::Context, l: &Look) {
        let Some((what, mut typed, mut wrong)) = self.pin_box.clone() else { return };
        let mut open = true;
        let m = egui::Modal::new(egui::Id::unique("pin")).frame(card(l).inner_margin(Margin::same(24))).show(ctx, |ui| {
            ui.set_width(340.0);
            let title = match &what {
                PinFor::New => self.t("PIN nou", "New PIN").to_string(),
                PinFor::Unlock => self.t("PIN-ul acestui PC", "This PC's PIN").into(),
                PinFor::Enter(_, name) => format!("{} {name}", self.t("PIN-ul de la", "The PIN of")),
            };
            let lab = ui.label(RichText::new(title).font(bold(18.0)).color(l.tx));
            if what == PinFor::New {
                ui.add_space(6.0);
                ui.label(RichText::new(self.t("Cel puțin 6 cifre. Dacă îl uiți, trebuie reinstalat Nremote pe acest PC.", "At least 6 digits. If you forget it, Nremote has to be installed again on this PC.")).font(text(14.5)).color(l.mu));
            }
            ui.add_space(14.0);
            let r = ui.add(egui::TextEdit::singleline(&mut typed).password(true).font(text(18.0)).char_limit(20).margin(Margin::symmetric(12, 10)).text_color(l.tx).background_color(l.bg).desired_width(f32::INFINITY)).labelled_by(lab.id);
            r.request_focus();
            if r.changed() {
                typed.retain(|c| c.is_ascii_digit());
                wrong = "";
            }
            let say = match wrong {
                "no" => self.t("PIN greșit.", "Wrong PIN."),
                "wait" => self.t("Prea multe încercări. Încearcă peste o oră.", "Too many tries. Try again in an hour."),
                "guest" => self.t("Nu se poate schimba cât timp e cineva conectat la acest PC.", "It can't be changed while someone is connected to this PC."),
                "net" => self.t("Nu a mers. Mai încearcă o dată.", "It didn't work. Try again."),
                _ => "",
            };
            if !say.is_empty() {
                ui.add_space(8.0);
                ui.label(RichText::new(say).font(text(14.5)).color(l.dg));
            }
            ui.add_space(18.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let good = typed.len() >= 6 && !self.busy;
                let go = button(ui, l, if what == PinFor::New { self.t("Salvează", "Save") } else { "OK" }, Kind::Main, good).clicked();
                if good && (go || ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                    self.busy = true;
                    let (w, p, old) = (what.clone(), typed.clone(), self.pin.clone().unwrap_or_default());
                    self.job(ui.ctx(), move || {
                        let r = match &w {
                            PinFor::New => call::<serde_json::Value>(Op::SetPin { pin: old, new: p.clone() }).map(|_| String::new()),
                            PinFor::Unlock => call::<serde_json::Value>(Op::MyPin { pin: p.clone() }).map(|_| String::new()),
                            PinFor::Enter(id, _) => call::<String>(Op::Pin { id: id.clone(), pin: p.clone() }),
                        };
                        Done::Pin(w, p, r)
                    });
                }
                if button(ui, l, self.t("Renunță", "Cancel"), Kind::Plain, true).clicked() {
                    open = false;
                }
            });
        });
        self.pin_box = (open && !m.should_close()).then_some((what, typed, wrong));
    }

    /// A change of who may get in: at once, or first the PIN.
    fn change(&mut self, v: &View, op: impl FnOnce(String) -> Op) -> bool {
        if !v.guests.is_empty() {
            self.error = Some("guest");
            return false;
        }
        if v.has_pin && self.pin.is_none() {
            self.pin_box = Some((PinFor::Unlock, String::new(), ""));
            return false;
        }
        self.error = None;
        self.fire(op(self.pin.clone().unwrap_or_default()));
        true
    }

    fn pc(&mut self, ui: &mut Ui, l: &Look, p: Option<&PeerView>, name: &str, last: bool) {
        let w = ui.available_width();
        let h = 64.0;
        let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
        let guests = if p.is_none() { self.view.lock().unwrap().as_ref().map(|v| v.guests.join(", ")).unwrap_or_default() } else { String::new() };
        let (label, col, full) = match p.map(|p| p.status) {
            None => (self.t("Acest PC", "This PC"), if guests.is_empty() { l.mu } else { l.sl }, !guests.is_empty()),
            _ if p.is_some_and(|p| p.phone) => (self.t("Telefon", "Phone"), l.mu, p.is_some_and(|p| p.status == Status::On)),
            Some(Status::On) => (self.t("Pornit", "On"), l.ok, true),
            Some(Status::Waking) => (self.t("Se trezește...", "Waking up..."), l.sl, true),
            Some(Status::Sleep) => (self.t("În sleep", "Asleep"), l.sl, false),
            Some(Status::Off) => (self.t("Oprit", "Off"), l.mu, false),
            Some(Status::Unknown) => (self.t("Fără legătură", "Not reachable"), l.mu, false),
        };
        let x = rect.left() + (w * 0.44).max(170.0);
        let mid = rect.center().y;
        let clip = Rect::from_min_max(rect.min, Pos2::new(x - 24.0, rect.bottom()));
        ui.painter().with_clip_rect(clip).text(Pos2::new(rect.left() + 20.0, mid), Align2::LEFT_CENTER, name, bold(16.5), l.tx);
        if full {
            ui.painter().circle_filled(Pos2::new(x, mid), 5.5, col);
        } else {
            ui.painter().circle_stroke(Pos2::new(x, mid), 4.5, Stroke::new(2.0, col));
        }
        let mut s = label.to_string();
        if !guests.is_empty() {
            s += &format!(", {} {guests}", self.t("conectat acum:", "connected now:"));
        }
        if p.is_some_and(|p| p.relay) {
            s += self.t(", prin releu", ", via relay");
        }
        ui.painter().text(Pos2::new(x + 16.0, mid), Align2::LEFT_CENTER, s, text(15.0), col);
        // Nothing to press while it wakes up.
        if let Some(p) = p.filter(|p| p.status != Status::Waking && !p.phone) {
            let area = Rect::from_min_max(Pos2::new(x + 110.0, rect.top()), Pos2::new(rect.right() - 16.0, rect.bottom()));
            ui.scope_builder(egui::UiBuilder::new().max_rect(area).id_salt(&p.id).layout(Layout::right_to_left(Align::Center)), |ui| match p.status {
                Status::On => {
                    let busy = self.opening.as_ref().is_some_and(|o| o.0 == p.id);
                    if button(ui, l, self.t("Conectare", "Connect"), Kind::Main, !busy).clicked() {
                        self.start(ui.ctx(), p.id.clone(), p.name.clone());
                    }
                }
                _ => {
                    if button(ui, l, self.t("Pornește", "Wake"), Kind::Plain, true).clicked() {
                        self.fire(Op::Wake { id: p.id.clone() });
                    }
                }
            });
        }
        if !last {
            ui.painter().hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, l.ln));
        }
    }

    fn add(&mut self, ui: &mut Ui, l: &Look, v: &View) {
        centered(ui, 460.0, |ui| {
            if let Some(code) = &v.code {
                card(l).inner_margin(Margin::same(24)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(self.t("Codul acestui PC", "This PC's code")).font(bold(16.0)).color(l.tx));
                    ui.add_space(10.0);
                    let r = ui.add(egui::Label::new(RichText::new(code).font(FontId::monospace(32.0)).color(l.tx)).sense(Sense::click())).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(self.t("Copiază", "Copy"));
                    if r.clicked() {
                        ui.ctx().copy_text(code.clone());
                    }
                    ui.add_space(10.0);
                    let h = v.code_left / 3600;
                    let left = match (self.prefs.en, h) {
                        (false, 0) => "Valabil mai puțin de o oră".into(),
                        (false, h) if h >= 20 => format!("Valabil încă {h} de ore"),
                        (false, h) => format!("Valabil încă {h} ore"),
                        (true, 0) => "Valid for less than an hour".into(),
                        (true, h) => format!("Valid for {h} more hours"),
                    };
                    ui.label(RichText::new(left).font(text(14.5)).color(l.mu));
                });
                ui.add_space(16.0);
            }
            card(l).inner_margin(Margin::same(24)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                if let Some(name) = self.found.clone() {
                    ui.label(RichText::new(self.t("Adaugi acest PC?", "Add this PC?")).font(text(15.0)).color(l.mu));
                    ui.add_space(6.0);
                    ui.label(RichText::new(name).font(bold(22.0)).color(l.tx));
                    ui.add_space(18.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if button(ui, l, self.t("Adaugă", "Add"), Kind::Main, !self.busy).clicked() {
                            self.busy = true;
                            let code = self.code.clone();
                            self.job(ui.ctx(), move || Done::Added(call(Op::Add { code })));
                        }
                        if button(ui, l, self.t("Renunță", "Cancel"), Kind::Plain, !self.busy).clicked() {
                            self.found = None;
                        }
                        if self.busy {
                            ui.spinner();
                        }
                    });
                    return;
                }
                let lab = ui.label(RichText::new(self.t("Codul celuilalt PC", "The other PC's code")).font(bold(16.0)).color(l.tx));
                ui.add_space(12.0);
                let e = egui::TextEdit::singleline(&mut self.code)
                    .font(FontId::monospace(24.0))
                    .char_limit(14)
                    .hint_text(RichText::new("XXXXX-XXXXX").font(FontId::monospace(24.0)).color(l.ln))
                    .margin(Margin::symmetric(14, 11))
                    .text_color(l.tx)
                    .background_color(l.bg)
                    .desired_width(f32::INFINITY);
                let r = ui.add_enabled(!self.busy, e).labelled_by(lab.id);
                if r.changed() {
                    self.code = self.code.to_uppercase();
                    self.error = None;
                }
                let full = self.code.chars().filter(|c| c.is_ascii_alphanumeric()).count() == 10;
                if let Some(e) = self.error {
                    ui.add_space(10.0);
                    let m = if e == "code" {
                        self.t("Codul nu e bun, a expirat sau celălalt PC e oprit.", "The code is wrong, expired, or the other PC is off.")
                    } else {
                        self.t("Nu am ajuns la celălalt PC. Mai încearcă o dată.", "Couldn't reach the other PC. Try again.")
                    };
                    ui.label(RichText::new(m).font(text(14.5)).color(l.dg));
                }
                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let b = button(ui, l, self.t("Continuă", "Continue"), Kind::Main, full && !self.busy);
                    if (b.clicked() || enter) && full && !self.busy {
                        self.busy = true;
                        self.error = None;
                        let code = self.code.clone();
                        self.job(ui.ctx(), move || Done::Peeked(call(Op::Peek { code })));
                    }
                    if self.busy {
                        ui.spinner();
                    }
                });
            });
        });
    }

    fn settings(&mut self, ui: &mut Ui, l: &Look, v: &View) {
        centered(ui, 620.0, |ui| {
            card(l).show(ui, |ui| {
                row(ui, l, false, self.t("Limbă", "Language"), |ui| {
                    if let Some(i) = choice(ui, l, ["Română", "English"], self.prefs.en as usize) {
                        self.prefs.en = i == 1;
                        self.prefs.save();
                    }
                });
                row(ui, l, false, self.t("Temă", "Theme"), |ui| {
                    if let Some(i) = choice(ui, l, [self.t("Deschisă", "Light"), self.t("Întunecată", "Dark")], self.prefs.dark as usize) {
                        self.prefs.dark = i == 1;
                        self.prefs.save();
                    }
                });
                let name = self.t("Fără sleep când e la priză", "No sleep when plugged in");
                row(ui, l, false, name, |ui| {
                    if switch(ui, l, v.stay, name).clicked() {
                        if let Some(x) = self.view.lock().unwrap().as_mut() {
                            x.stay = !v.stay;
                        }
                        self.fire(Op::Stay { on: !v.stay });
                    }
                });
                row(ui, l, false, self.t("Acces la acest PC", "Access to this PC"), |ui| {
                    if let Some(i) = choice(ui, l, [self.t("Oricând", "Any time"), self.t("Cu permisiune", "With permission")], v.asks as usize) {
                        if i != v.asks as usize && self.change(v, |pin| Op::Asks { on: i == 1, pin }) {
                            if let Some(x) = self.view.lock().unwrap().as_mut() {
                                x.asks = i == 1;
                            }
                        }
                    }
                });
                if v.asks {
                    row(ui, l, false, self.t("PIN pentru acces fără acord", "PIN to get in without the yes"), |ui| {
                        if button(ui, l, if v.has_pin { self.t("Schimbă", "Change") } else { self.t("Pune PIN", "Set a PIN") }, Kind::Plain, true).clicked() {
                            if !v.guests.is_empty() {
                                self.error = Some("guest");
                            } else if v.has_pin && self.pin.is_none() {
                                self.pin_box = Some((PinFor::Unlock, String::new(), ""));
                            } else {
                                self.pin_box = Some((PinFor::New, String::new(), ""));
                            }
                        }
                        if v.has_pin && button(ui, l, self.t("Scoate", "Remove"), Kind::Danger, true).clicked() && self.change(v, |pin| Op::SetPin { pin, new: String::new() }) {
                            self.pin = None;
                            if let Some(x) = self.view.lock().unwrap().as_mut() {
                                x.has_pin = false;
                            }
                        }
                    });
                }
                row(ui, l, true, self.t("Versiune", "Version"), |ui| {
                    let (busy, note) = match v.update_state.as_str() {
                        "checking" => (true, self.t("Se verifică...", "Checking...")),
                        "downloading" => (true, self.t("Se descarcă...", "Downloading...")),
                        "installing" => (true, self.t("Se instalează...", "Installing...")),
                        "latest" => (false, self.t("la zi", "up to date")),
                        "ready" => (false, self.t("e una nouă", "there is a new one")),
                        "error" => (false, self.t("nu am ajuns la noraz.ro", "couldn't reach noraz.ro")),
                        _ => (false, ""),
                    };
                    if button(ui, l, self.t("Actualizează acum", "Update now"), Kind::Plain, !busy).clicked() {
                        if let Some(x) = self.view.lock().unwrap().as_mut() {
                            x.update_state = "checking".into();
                        }
                        self.fire(Op::Update);
                    }
                    ui.add_space(4.0);
                    if !note.is_empty() {
                        ui.label(RichText::new(note).font(text(14.0)).color(l.mu));
                    }
                    ui.label(RichText::new(&v.version).font(text(15.0)).color(l.mu));
                });
            });
            if self.error == Some("guest") {
                ui.add_space(12.0);
                ui.label(RichText::new(self.t("Nu se poate schimba cât timp e cineva conectat la acest PC.", "It can't be changed while someone is connected to this PC.")).font(text(14.5)).color(l.dg));
            }
            if v.asks && !v.peers.is_empty() {
                ui.add_space(20.0);
                ui.label(RichText::new(self.t("Intră fără să întrebe", "Get in without asking")).font(bold(15.0)).color(l.tx));
                ui.add_space(8.0);
                card(l).show(ui, |ui| {
                    for (i, p) in v.peers.iter().enumerate() {
                        ui.push_id(("always", &p.id), |ui| {
                            row(ui, l, i + 1 == v.peers.len(), &p.name, |ui| {
                                let on = v.always.contains(&p.id);
                                if switch(ui, l, on, &p.name).clicked() && self.change(v, |pin| Op::Always { id: p.id.clone(), on: !on, pin }) {
                                    if let Some(x) = self.view.lock().unwrap().as_mut() {
                                        x.always.retain(|a| *a != p.id);
                                        if !on {
                                            x.always.push(p.id.clone());
                                        }
                                    }
                                }
                            });
                        });
                    }
                });
            }
            {
                ui.add_space(20.0);
                card(l).show(ui, |ui| {
                    row(ui, l, v.peers.is_empty(), &v.name, |ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.add_space(-16.0);
                        // Under the other names' button: this PC can't be removed from here.
                        ui.add_space(if v.peers.is_empty() { 0.0 } else { self.remove_width });
                        if button(ui, l, self.t("Redenumește", "Rename"), Kind::Quiet, true).clicked() {
                            self.renaming = Some((String::new(), v.name.clone()));
                        }
                    });
                    for (i, p) in v.peers.iter().enumerate() {
                        ui.push_id(&p.id, |ui| {
                            row(ui, l, i + 1 == v.peers.len(), &p.name, |ui| {
                                ui.spacing_mut().item_spacing.x = 0.0;
                                // The label, not its invisible box, lines up with the rows above.
                                ui.add_space(-16.0);
                                let r = button(ui, l, self.t("Elimină", "Remove"), Kind::Danger, true);
                                self.remove_width = r.rect.width();
                                if r.clicked() {
                                    self.removing = Some(p.clone());
                                }
                                if button(ui, l, self.t("Redenumește", "Rename"), Kind::Quiet, true).clicked() {
                                    self.renaming = Some((p.id.clone(), p.name.clone()));
                                }
                            });
                        });
                    }
                });
            }
            ui.add_space(20.0);
            ui.vertical_centered(|ui| ui.label(RichText::new("by norAz").font(text(14.0)).color(l.mu)));
        });
        if let Some((id, mut name)) = self.renaming.clone() {
            let mut open = true;
            let m = egui::Modal::new(egui::Id::unique("rename")).frame(card(l).inner_margin(Margin::same(24))).show(ui.ctx(), |ui| {
                ui.set_width(340.0);
                let lab = ui.label(RichText::new(self.t("Numele PC-ului", "PC name")).font(bold(18.0)).color(l.tx));
                ui.add_space(14.0);
                let r = field(ui, l, &mut name, 40).labelled_by(lab.id);
                r.request_focus();
                ui.add_space(18.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let good = !name.trim().is_empty();
                    let save = button(ui, l, self.t("Salvează", "Save"), Kind::Main, good).clicked();
                    if good && (save || ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                        if let Some(x) = self.view.lock().unwrap().as_mut() {
                            match x.peers.iter_mut().find(|p| p.id == id) {
                                Some(p) => p.name = name.trim().into(),
                                None => x.name = name.trim().into(),
                            }
                        }
                        self.fire(Op::Rename { id: id.clone(), name: name.clone() });
                        open = false;
                    }
                    if button(ui, l, self.t("Renunță", "Cancel"), Kind::Plain, true).clicked() {
                        open = false;
                    }
                });
            });
            self.renaming = (open && !m.should_close()).then_some((id, name));
        }
        if let Some(p) = self.removing.clone() {
            let m = egui::Modal::new(egui::Id::unique("remove")).frame(card(l).inner_margin(Margin::same(24))).show(ui.ctx(), |ui| {
                ui.set_width(340.0);
                ui.label(RichText::new(if self.prefs.en { format!("Remove {}?", p.name) } else { format!("Elimini {}?", p.name) }).font(bold(18.0)).color(l.tx));
                ui.add_space(8.0);
                ui.label(RichText::new(self.t("Nu va mai avea acces la celelalte PC-uri.", "It will lose access to the other PCs.")).font(text(14.5)).color(l.mu));
                ui.add_space(18.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if button(ui, l, self.t("Elimină", "Remove"), Kind::Main, true).clicked() {
                        self.fire(Op::Remove { id: p.id.clone() });
                        self.removing = None;
                    }
                    if button(ui, l, self.t("Renunță", "Cancel"), Kind::Plain, true).clicked() {
                        self.removing = None;
                    }
                });
            });
            if m.should_close() {
                self.removing = None;
            }
        }
    }
}

fn open(id: String, name: String) -> Result<()> {
    let o: Opened = call(Op::Open { id: id.clone() })?;
    let p = Prefs::load();
    os::prepare_engine_viewer(p.en, p.dark);
    // On a locked PC all screens at once: the password may be asked on any of them.
    let about = serde_json::json!({ "id": id, "name": name, "exe": std::env::current_exe()?, "en": p.en, "dark": p.dark, "all": o.locked });
    os::describe_desktop(o.port, &about)?;
    std::process::Command::new(os::engine()).args(["--connect", &format!("127.0.0.1:{}", o.port), "--password", &o.password]).spawn()?;
    // Lives as long as the desktop window, even if this one is closed.
    std::process::Command::new(std::env::current_exe()?).args(["session", &o.port.to_string(), &id, &name]).spawn()?;
    // The viewer takes a moment to show up; the button stays off meanwhile.
    std::thread::sleep(Duration::from_secs(3));
    Ok(())
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.results();
        self.frames += 1;
        if self.frames == 3 {
            note(&format!("{} ok", self.way));
        }
        let l = if self.prefs.dark { DARK } else { LIGHT };
        let ctx = ui.ctx().clone();
        let mut vis = if self.prefs.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        vis.panel_fill = l.bg;
        vis.window_fill = l.sf;
        vis.selection.bg_fill = l.sel;
        vis.selection.stroke = Stroke::new(1.5, l.ac);
        vis.widgets.inactive.bg_stroke = Stroke::new(1.0, l.mu);
        ctx.set_visuals(vis);
        if let Some((id, name, since)) = self.knock.clone() {
            return self.door(ui, &l, &id, &name, since);
        }
        if let Some(version) = self.ask.clone() {
            return self.question(ui, &l, &version);
        }
        egui::Panel::top("head").frame(Frame::new().fill(l.sf).inner_margin(Margin::symmetric(0, 6))).show(ui, |ui| self.header(ui, &l));
        #[cfg(windows)]
        if self.tray && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            crate::tray::hide();
        }
        for f in &mut self.files {
            f.results();
        }
        if ctx.input(|i| i.viewport().close_requested()) && self.files.iter().any(|f| f.busy()) && !self.closing {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.closing = true;
        }
        if self.closing {
            let m = egui::Modal::new(egui::Id::unique("closing")).frame(card(&l).inner_margin(Margin::same(24))).show(&ctx, |ui| {
                ui.set_width(340.0);
                ui.label(RichText::new(self.t("Încă se copiază fișiere.", "Files are still being copied.")).font(bold(18.0)).color(l.tx));
                ui.add_space(18.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let stay = button(ui, &l, self.t("Continuă copierea", "Keep copying"), Kind::Main, true).clicked();
                    if button(ui, &l, self.t("Închide", "Close"), Kind::Plain, true).clicked() {
                        self.files.clear();
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    stay
                }).inner
            });
            if m.inner || m.should_close() {
                self.closing = false;
            }
        }
        self.pin_modal(&ctx, &l);
        if self.screen == Screen::Files {
            let en = self.prefs.en;
            if let Some(f) = self.files.iter_mut().find(|f| f.id == self.current) {
                egui::CentralPanel::default().frame(Frame::new().fill(l.bg).inner_margin(Margin::same(8))).show(ui, |ui| f.show(ui, &l, en));
            }
            return;
        }
        egui::CentralPanel::default().frame(Frame::new().fill(l.bg)).show(ui, |ui| {
            let v = self.view.lock().unwrap().clone();
            ScrollArea::vertical().auto_shrink(false).show(ui, |ui| match v {
                None => {
                    ui.add_space(80.0);
                    ui.vertical_centered(|ui| {
                        let why = self.silent.lock().unwrap().as_ref().filter(|s| s.0.elapsed().as_secs() > 15).map(|s| s.1.clone());
                        let m = if why.is_some() { self.t("Serviciul Nremote nu răspunde.", "The Nremote service doesn't answer.") } else { self.t("Se pornește...", "Starting...") };
                        ui.label(RichText::new(m).font(text(15.0)).color(l.mu));
                        if let Some(w) = why {
                            ui.add_space(8.0);
                            ui.label(RichText::new(w).font(text(13.0)).color(l.mu));
                        }
                    });
                }
                Some(v) => match self.screen {
                    Screen::List => self.list(ui, &l, &v),
                    Screen::Add => self.add(ui, &l, &v),
                    Screen::Settings => self.settings(ui, &l, &v),
                    Screen::Files => {}
                },
            });
        });
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn moves_on_after_a_silent_crash() {
        let f = super::first_way;
        assert_eq!([f(""), f("0 ok"), f("0 started"), f("1 ok"), f("1 started"), f("2 started"), f("?")], [0, 0, 1, 1, 2, 0, 0]);
    }
}

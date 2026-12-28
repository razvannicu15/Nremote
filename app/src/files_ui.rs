//! The file screen, after Ncommander: two panels, a cursor, marked files and the
//! same keys (F2, F5-F8, Insert, Tab).

use std::{
    collections::BTreeSet,
    path::PathBuf,
    sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}, mpsc},
    time::{Duration, Instant},
};

use anyhow::Result;
use eframe::egui::{self, Align, Align2, Color32, CornerRadius, CursorIcon, Frame, Key, Layout, Margin, Modifiers, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui, vec2};

use crate::{
    files::{Drive, Item, Plan, Side, join, parent},
    ui::{Kind, Look, bold, button, c, card, field, text},
};

const ROW: f32 = 25.0;

#[derive(Clone, Copy, PartialEq)]
enum Col {
    Name,
    Ext,
    Size,
    Time,
}

struct Pane {
    side: Side,
    name: String,
    drives: Vec<Drive>,
    path: String,
    /// In the order shown; ".." first, except at the root.
    items: Vec<Item>,
    cur: usize,
    marks: BTreeSet<String>,
    sort: (Col, bool),
    error: Option<String>,
    loading: bool,
    seq: u64,
    /// The cursor moved by keyboard: bring it into view.
    follow: bool,
}

enum Msg {
    Drives(usize, Result<Vec<Drive>>),
    List { pane: usize, seq: u64, path: String, focus: Option<String>, items: Result<Vec<Item>> },
    Planned(Result<Plan>),
    /// Something small is done: read the panels again.
    Changed(Result<()>),
    Finished(Result<bool>),
}

enum Dlg {
    Mkdir(String),
    Rename(String, String),
    Delete(Vec<String>),
    Clash(Box<Plan>),
    Error(String),
}

#[derive(Default)]
struct Progress {
    file: String,
    done: u64,
    total: u64,
    /// Bytes and moments of the last seconds, for the speed.
    marks: Vec<(Instant, u64)>,
}

struct Job {
    p: Arc<Mutex<Progress>>,
    stop: Arc<AtomicBool>,
    moving: bool,
}

pub struct Files {
    pub id: String,
    panes: [Pane; 2],
    act: usize,
    dlg: Option<Dlg>,
    /// The dialog has just opened: its field takes the keyboard.
    fresh: bool,
    planning: Option<bool>,
    job: Option<Job>,
    ctx: egui::Context,
    tx: mpsc::Sender<Msg>,
    rx: mpsc::Receiver<Msg>,
}

fn size(n: u64, en: bool) -> String {
    let (v, u) = match n {
        0..=999 => return format!("{n} b"),
        1_000..=1_023_999 => (n as f64 / 1024.0, "k"),
        1_024_000..=1_073_741_823 => (n as f64 / 1048576.0, "M"),
        _ => (n as f64 / 1073741824.0, "G"),
    };
    let s = format!("{v:.2} {u}");
    if en { s } else { s.replace('.', ",") }
}

fn when(t: i64) -> String {
    use chrono::TimeZone;
    chrono::Local.timestamp_opt(t, 0).single().map(|d| d.format("%d.%m.%Y %H:%M").to_string()).unwrap_or_default()
}

fn split(i: &Item) -> (&str, &str) {
    match i.n.rfind('.') {
        Some(p) if !i.dir && p > 0 => (&i.n[..p], &i.n[p + 1..]),
        _ => (&i.n, ""),
    }
}

fn order(v: &mut [Item], (col, down): (Col, bool)) {
    v.sort_by(|a, b| {
        // Folders stay on top, whatever the column.
        b.dir.cmp(&a.dir).then_with(|| {
            let name = || a.n.to_lowercase().cmp(&b.n.to_lowercase());
            let o = match col {
                Col::Name => name(),
                Col::Ext => split(a).1.to_lowercase().cmp(&split(b).1.to_lowercase()).then_with(name),
                Col::Size => a.size.cmp(&b.size).then_with(name),
                Col::Time => a.time.cmp(&b.time).then_with(name),
            };
            if down { o.reverse() } else { o }
        })
    });
}

fn memory() -> PathBuf {
    std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Nremote").join("folders.json")
}

fn remembered() -> std::collections::BTreeMap<String, String> {
    std::fs::read(memory()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Errors come in the system's words; the usual ones get plain ones.
fn plain(e: &str, en: bool) -> String {
    let t = |ro: &str, x: &str| if en { x.to_string() } else { ro.to_string() };
    let l = e.to_lowercase();
    if l == "refused" {
        t("Pe celălalt PC nu s-a dat permisiunea.", "Access wasn't allowed on the other PC.")
    } else if l.contains("link lost") || l.contains("offline") || l.contains("service") {
        t("Legătura cu celălalt PC s-a întrerupt. Verifică dacă e pornit și are ultima versiune Nremote.", "The link to the other PC broke. Check that it is on and has the latest Nremote.")
    } else if l.contains("os error 5)") || l.contains("os error 13)") {
        t("Windows nu dă acces aici.", "Windows doesn't allow access here.")
    } else if l.contains("os error 112)") || l.contains("os error 28)") {
        t("Discul e plin.", "The disk is full.")
    } else if l.contains("os error 32)") {
        t("Fișierul e folosit de alt program.", "The file is in use by another program.")
    } else if l.contains("has changed") {
        t("Fișierul s-a schimbat în timpul copierii.", "The file changed while being copied.")
    } else if l.contains("same name") {
        t("Un folder și un fișier au același nume.", "A folder and a file have the same name.")
    } else if l == "exists" {
        t("Există deja ceva cu acest nume.", "That name is already taken.")
    } else {
        e.into()
    }
}

impl Files {
    pub fn new(ctx: &egui::Context, id: &str, names: [String; 2], far: Side, demo: bool) -> Self {
        let (tx, rx) = mpsc::channel();
        let [a, b] = names;
        let pane = |side, name| Pane { side, name, drives: vec![], path: String::new(), items: vec![], cur: 0, marks: BTreeSet::new(), sort: (Col::Name, false), error: None, loading: true, seq: 0, follow: false };
        let mut f = Self { id: id.into(), panes: [pane(Side::Here, a), pane(far, b)], act: 1, dlg: None, fresh: false, planning: None, job: None, ctx: ctx.clone(), tx, rx };
        if demo {
            f.demo();
            return f;
        }
        for i in 0..2 {
            let side = f.panes[i].side.clone();
            f.work(move || Msg::Drives(i, side.drives()));
        }
        f
    }

    fn work(&self, job: impl FnOnce() -> Msg + Send + 'static) {
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(job());
            ctx.request_repaint();
        });
    }

    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    fn go(&mut self, i: usize, path: String, focus: Option<String>) {
        let p = &mut self.panes[i];
        p.seq += 1;
        p.loading = true;
        let (side, seq) = (p.side.clone(), p.seq);
        self.work(move || Msg::List { pane: i, seq, items: side.list(&path), path, focus });
    }

    fn refresh(&mut self) {
        for i in 0..2 {
            let p = &self.panes[i];
            if !p.path.is_empty() {
                let (path, focus) = (p.path.clone(), p.items.get(p.cur).map(|x| x.n.clone()));
                self.go(i, path, focus);
            }
        }
    }

    pub fn results(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Drives(i, Ok(d)) => {
                    let first = self.panes[i].path.is_empty();
                    self.panes[i].drives = d;
                    if first {
                        let key = if i == 0 { format!("{} here", self.id) } else { self.id.clone() };
                        let root = self.panes[i].drives.first().map(|d| d.root.clone()).unwrap_or_default();
                        let home = if i == 0 { std::env::var("USERPROFILE").unwrap_or(root) } else { root };
                        self.go(i, remembered().get(&key).cloned().unwrap_or(home), None);
                    }
                }
                Msg::Drives(i, Err(e)) => {
                    self.panes[i].loading = false;
                    self.panes[i].error = Some(format!("{e:#}"));
                }
                Msg::List { pane, seq, path, focus, items } => {
                    let first = self.panes[pane].path.is_empty();
                    let p = &mut self.panes[pane];
                    if p.seq != seq {
                        continue;
                    }
                    p.loading = false;
                    match items {
                        Ok(mut v) => {
                            order(&mut v, p.sort);
                            if parent(&path).is_some() {
                                v.insert(0, Item { n: "..".into(), dir: true, size: 0, time: 0 });
                            }
                            if p.path != path {
                                p.marks.clear();
                                p.cur = 0;
                            }
                            p.marks.retain(|m| v.iter().any(|i| i.n == *m));
                            p.path = path;
                            p.items = v;
                            p.error = None;
                            if let Some(i) = focus.and_then(|f| p.items.iter().position(|i| i.n == f)) {
                                p.cur = i;
                            }
                            p.cur = p.cur.min(p.items.len().saturating_sub(1));
                            p.follow = true;
                            let mut m = remembered();
                            m.insert(if pane == 0 { format!("{} here", self.id) } else { self.id.clone() }, p.path.clone());
                            let _ = std::fs::write(memory(), serde_json::to_vec(&m).unwrap_or_default());
                        }
                        // The remembered folder is gone: start from the disk.
                        Err(_) if first && p.drives.first().is_some_and(|d| d.root != path) => {
                            let root = p.drives[0].root.clone();
                            self.go(pane, root, None);
                        }
                        Err(e) if first => p.error = Some(format!("{e:#}")),
                        Err(e) => self.dialog(Dlg::Error(format!("{e:#}"))),
                    }
                }
                Msg::Planned(Ok(p)) => {
                    self.planning = None;
                    if p.clashes > 0 { self.dialog(Dlg::Clash(Box::new(p))) } else { self.start(p, false) }
                }
                Msg::Planned(Err(e)) => {
                    self.planning = None;
                    self.dialog(Dlg::Error(format!("{e:#}")));
                }
                Msg::Changed(r) => {
                    if let Err(e) = r {
                        self.dialog(Dlg::Error(format!("{e:#}")));
                    }
                    self.refresh();
                }
                Msg::Finished(r) => {
                    self.job = None;
                    if let Err(e) = r {
                        self.dialog(Dlg::Error(format!("{e:#}")));
                    } else {
                        self.panes.iter_mut().for_each(|p| p.marks.clear());
                    }
                    for i in 0..2 {
                        let side = self.panes[i].side.clone();
                        self.work(move || Msg::Drives(i, side.drives()));
                    }
                    self.refresh();
                }
            }
        }
    }

    fn dialog(&mut self, d: Dlg) {
        self.dlg = Some(d);
        self.fresh = true;
    }

    /// The marked ones, or the one under the cursor.
    fn chosen(&self) -> Vec<String> {
        let p = &self.panes[self.act];
        if !p.marks.is_empty() {
            return p.items.iter().filter(|i| p.marks.contains(&i.n)).map(|i| i.n.clone()).collect();
        }
        p.items.get(p.cur).filter(|i| i.n != "..").map(|i| i.n.clone()).into_iter().collect()
    }

    fn copy(&mut self, moving: bool) {
        let names = self.chosen();
        if names.is_empty() || self.job.is_some() || self.planning.is_some() || self.panes.iter().any(|p| p.path.is_empty()) {
            return;
        }
        self.planning = Some(moving);
        let (a, b) = (&self.panes[self.act], &self.panes[1 - self.act]);
        let (from, src, to, dst) = (a.side.clone(), a.path.clone(), b.side.clone(), b.path.clone());
        self.work(move || Msg::Planned(Plan::new(from, src, names, to, dst, moving)));
    }

    fn start(&mut self, plan: Plan, replace: bool) {
        let p = Arc::new(Mutex::new(Progress { total: plan.total, ..Default::default() }));
        let stop = Arc::new(AtomicBool::new(false));
        self.job = Some(Job { p: p.clone(), stop: stop.clone(), moving: plan.moving });
        let ctx = self.ctx.clone();
        self.work(move || {
            let mut shown = Instant::now();
            Msg::Finished(plan.run(replace, &mut |file, n| {
                let mut g = p.lock().unwrap();
                if g.file != file {
                    g.file = file.into();
                }
                g.done += n;
                let now = Instant::now();
                if g.marks.last().is_none_or(|m| now - m.0 > Duration::from_millis(250)) {
                    let d = g.done;
                    g.marks.push((now, d));
                    g.marks.retain(|m| now - m.0 < Duration::from_secs(5));
                }
                if now - shown > Duration::from_millis(100) {
                    shown = now;
                    ctx.request_repaint();
                }
                !stop.load(Ordering::Relaxed)
            }))
        });
    }

    fn enter(&mut self) {
        let p = &self.panes[self.act];
        let Some(i) = p.items.get(p.cur).filter(|i| i.dir).cloned() else { return };
        if i.n == ".." {
            return self.up();
        }
        self.go(self.act, join(&p.path, &i.n), None);
    }

    fn up(&mut self) {
        let p = &self.panes[self.act];
        let name = std::path::Path::new(&p.path).file_name().map(|n| n.to_string_lossy().to_string());
        if let Some(up) = parent(&p.path) {
            self.go(self.act, up, name);
        }
    }

    fn command(&mut self, k: Key) {
        let names = self.chosen();
        match k {
            Key::F2 => {
                if let [n] = names.as_slice() {
                    self.dialog(Dlg::Rename(n.clone(), n.clone()));
                }
            }
            Key::F5 => self.copy(false),
            Key::F6 => self.copy(true),
            Key::F7 if !self.panes[self.act].path.is_empty() => self.dialog(Dlg::Mkdir(String::new())),
            Key::F8 | Key::Delete if !names.is_empty() => self.dialog(Dlg::Delete(names)),
            _ => {}
        }
    }

    fn keys(&mut self, ui: &Ui, page: usize) {
        let mut hit = vec![];
        ui.input_mut(|i| {
            for k in [Key::F2, Key::F5, Key::F6, Key::F7, Key::F8, Key::Delete, Key::Tab, Key::Enter, Key::Backspace, Key::Insert, Key::Space, Key::ArrowUp, Key::ArrowDown, Key::PageUp, Key::PageDown, Key::Home, Key::End] {
                for _ in 0..i.count_and_consume_key(Modifiers::NONE, k) {
                    hit.push(k);
                }
            }
            if i.consume_key(Modifiers::CTRL, Key::A) {
                hit.push(Key::A);
            }
            if i.consume_key(Modifiers::CTRL, Key::R) {
                hit.push(Key::R);
            }
        });
        for k in hit {
            let p = &mut self.panes[self.act];
            let last = p.items.len().saturating_sub(1);
            let to = match k {
                Key::ArrowUp => p.cur.saturating_sub(1),
                Key::ArrowDown => p.cur + 1,
                Key::PageUp => p.cur.saturating_sub(page),
                Key::PageDown => p.cur + page,
                Key::Home => 0,
                Key::End => last,
                Key::Insert | Key::Space => {
                    p.toggle(p.cur);
                    p.cur + (k == Key::Insert) as usize
                }
                Key::A => {
                    p.marks = p.items.iter().filter(|i| i.n != "..").map(|i| i.n.clone()).collect();
                    continue;
                }
                Key::R => {
                    self.refresh();
                    continue;
                }
                Key::Tab => {
                    self.act = 1 - self.act;
                    continue;
                }
                Key::Enter => {
                    self.enter();
                    continue;
                }
                Key::Backspace => {
                    self.up();
                    continue;
                }
                k => {
                    self.command(k);
                    continue;
                }
            };
            p.cur = to.min(last);
            p.follow = true;
        }
    }

    pub fn show(&mut self, ui: &mut Ui, l: &Look, en: bool) {
        let t = |ro: &'static str, x: &'static str| if en { x } else { ro };
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        let bar = 38.0 + if self.job.is_some() || self.planning.is_some() { 52.0 } else { 0.0 };
        let h = (ui.available_height() - bar - 10.0).max(160.0);
        if self.dlg.is_none() {
            self.keys(ui, ((h - 130.0) / ROW).max(1.0) as usize);
        }
        let w = (ui.available_width() - 8.0) / 2.0;
        ui.horizontal(|ui| {
            for i in 0..2 {
                ui.allocate_ui_with_layout(vec2(w, h), Layout::top_down(Align::Min), |ui| {
                    ui.set_min_size(vec2(w, h));
                    ui.push_id(i, |ui| self.pane(ui, l, i, en, h));
                });
            }
        });
        if let Some(j) = &self.job {
            let stop = progress(ui, l, j, en);
            if stop {
                j.stop.store(true, Ordering::Relaxed);
            }
        } else if self.planning.is_some() {
            card(l).inner_margin(Margin::symmetric(14, 0)).show(ui, |ui| {
                let size = vec2(ui.available_width(), 42.0);
                ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| ui.label(RichText::new(t("Se pregătește...", "Preparing...")).font(text(14.5)).color(l.mu)));
            });
        }
        ui.horizontal(|ui| {
            let all = [(Key::F2, "F2", t("Redenumire", "Rename")), (Key::F5, "F5", t("Copiere", "Copy")), (Key::F6, "F6", t("Mutare", "Move")), (Key::F7, "F7", t("Folder nou", "New folder")), (Key::F8, "F8", t("Ștergere", "Delete"))];
            let w = (ui.available_width() - 8.0 * 4.0) / 5.0;
            for (k, key, name) in all {
                let (r, resp) = ui.allocate_exact_size(vec2(w, 36.0), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Button, true, name));
                let p = ui.painter();
                p.rect(r, CornerRadius::same(7), l.sf, Stroke::new(1.0, if resp.hovered() { l.mu } else { l.ln }), StrokeKind::Inside);
                let a = p.layout_no_wrap(key.into(), bold(14.0), l.ac);
                let b = p.layout_no_wrap(name.into(), text(14.0), l.tx);
                let x = r.center().x - (a.size().x + 8.0 + b.size().x) / 2.0;
                let (ay, by) = (r.center().y - a.size().y / 2.0, r.center().y - b.size().y / 2.0);
                let bx = x + a.size().x + 8.0;
                p.galley(Pos2::new(x, ay), a, l.ac);
                p.galley(Pos2::new(bx, by), b, l.tx);
                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    self.command(k);
                }
            }
        });
        self.dialogs(ui, l, en);
    }

    fn pane(&mut self, ui: &mut Ui, l: &Look, i: usize, en: bool, h: f32) {
        let t = |ro: &'static str, x: &'static str| if en { x } else { ro };
        let active = self.act == i;
        ui.spacing_mut().item_spacing.y = 4.0;
        let mut open = None;
        let mut go_up = false;
        ui.horizontal(|ui| {
            ui.set_min_height(32.0);
            ui.spacing_mut().item_spacing.x = 3.0;
            ui.add_space(8.0);
            ui.label(RichText::new(&self.panes[i].name).font(bold(14.5)).color(l.tx));
            ui.add_space(8.0);
            let p = &self.panes[i];
            for d in &p.drives {
                let on = p.path.to_lowercase().starts_with(&d.root.to_lowercase());
                let name = d.root.trim_end_matches([':', '\\']).to_string();
                let (r, resp) = ui.allocate_exact_size(vec2(44.0, 28.0), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::selected(egui::accesskit::Role::Button, true, on, &name));
                let q = ui.painter();
                if on || resp.hovered() {
                    q.rect_filled(r, CornerRadius::same(7), if on { l.sel } else { l.ln });
                }
                let b = Rect::from_min_size(Pos2::new(r.left() + 7.0, r.center().y - 5.0), vec2(14.0, 10.0));
                q.rect_stroke(b, CornerRadius::same(2), Stroke::new(1.4, l.ac), StrokeKind::Inside);
                q.line_segment([b.left_bottom() + vec2(3.0, -3.0), b.left_bottom() + vec2(6.0, -3.0)], Stroke::new(1.4, l.ac));
                q.text(Pos2::new(b.right() + 6.0, r.center().y), Align2::LEFT_CENTER, &name, if on { bold(14.0) } else { text(14.0) }, l.tx);
                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    open = Some(d.root.clone());
                }
            }
            let (r, resp) = ui.allocate_exact_size(vec2(32.0, 28.0), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Button, true, t("Un nivel mai sus", "Up one level")));
            if resp.hovered() {
                ui.painter().rect_filled(r, CornerRadius::same(7), l.ln);
            }
            let (m, s) = (r.center(), Stroke::new(1.6, l.tx));
            ui.painter().line_segment([m + vec2(0.0, 6.0), m + vec2(0.0, -6.0)], s);
            ui.painter().line(vec![m + vec2(-4.5, -1.5), m + vec2(0.0, -6.0), m + vec2(4.5, -1.5)], s);
            go_up = resp.on_hover_cursor(CursorIcon::PointingHand).clicked();
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(8.0);
                let p = &self.panes[i];
                if let Some(d) = p.drives.iter().find(|d| p.path.to_lowercase().starts_with(&d.root.to_lowercase())) {
                    let s = format!("{} {}", size(d.free, en), t("liber", "free"));
                    ui.add(egui::Label::new(RichText::new(s).font(text(13.0)).color(l.mu)).truncate());
                }
            });
        });
        let mut click = None;
        let mut resort = None;
        Frame::new().fill(l.sf).stroke(Stroke::new(1.0, l.ln)).corner_radius(CornerRadius::same(10)).show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            let w = ui.available_width();
            ui.set_width(w);
            let p = &mut self.panes[i];
            // Path
            let (r, resp) = ui.allocate_exact_size(vec2(w, 31.0), Sense::click());
            if resp.clicked() {
                click = Some((p.cur, false, false));
            }
            let q = ui.painter().with_clip_rect(r.shrink2(vec2(10.0, 0.0)));
            ui.painter().rect_filled(r, CornerRadius { nw: 9, ne: 9, sw: 0, se: 0 }, if active { l.sel } else { l.bg });
            let shown = p.path.trim_end_matches('\\').split('\\').collect::<Vec<_>>().join("  ›  ");
            let g = q.layout_no_wrap(shown, bold(14.0), l.tx);
            // The end of a long path matters more than its start.
            let x = (r.right() - 12.0 - g.size().x).min(r.left() + 12.0);
            let y = r.center().y - g.size().y / 2.0;
            q.galley(Pos2::new(x, y), g, l.tx);
            // Columns
            let dates = w > 480.0;
            let right = r.right() - 14.0;
            let (cs, ce) = if dates { (right - 132.0, right - 246.0) } else { (right, right - 112.0) };
            let (r, _) = ui.allocate_exact_size(vec2(w, 27.0), Sense::hover());
            let mut head = |ui: &mut Ui, col: Col, name: &str, x: f32, left: bool| {
                let on = p.sort.0 == col;
                let font = if on { bold(13.0) } else { text(13.0) };
                let color = if on { l.ac } else { l.mu };
                let g = ui.painter().layout_no_wrap(name.into(), font, color);
                let at = Rect::from_min_size(Pos2::new(if left { x } else { x - g.size().x }, r.center().y - g.size().y / 2.0), g.size());
                let resp = ui.interact(at.expand(5.0), ui.scope_id().with(name), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                if on {
                    let m = Pos2::new(if left { at.right() + 9.0 } else { at.left() - 8.0 }, at.center().y);
                    let d = if p.sort.1 { -1.0 } else { 1.0 };
                    ui.painter().add(egui::Shape::convex_polygon(vec![m + vec2(-3.5, 2.0 * d), m + vec2(3.5, 2.0 * d), m + vec2(0.0, -2.5 * d)], color, Stroke::NONE));
                }
                ui.painter().galley(at.min, g, color);
                if resp.clicked() {
                    resort = Some((col, on && !p.sort.1));
                }
            };
            head(ui, Col::Name, t("Nume", "Name"), r.left() + 36.0, true);
            head(ui, Col::Ext, "Ext", ce, true);
            head(ui, Col::Size, t("Mărime", "Size"), cs, false);
            if dates {
                head(ui, Col::Time, t("Dată", "Date"), right, false);
            }
            ui.painter().hline(r.x_range(), r.bottom(), Stroke::new(1.0, l.ln));
            // Rows
            let list = (h - 36.0 - 31.0 - 27.0 - 28.0 - 4.0).max(60.0);
            if let Some(e) = &p.error {
                ui.allocate_ui(vec2(w, list), |ui| {
                    ui.set_min_size(vec2(w, list));
                    ui.add_space(24.0);
                    ui.vertical_centered(|ui| {
                        ui.set_max_width(w - 40.0);
                        ui.label(RichText::new(plain(e, en)).font(text(14.5)).color(l.dg));
                    });
                });
            } else {
                let mut area = ScrollArea::vertical().id_salt("rows").max_height(list).min_scrolled_height(list).auto_shrink(false);
                if std::mem::take(&mut p.follow) {
                    let id = ui.scope_id().with("top");
                    let mut top: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(0.0);
                    let y = p.cur as f32 * ROW;
                    top = top.clamp((y + ROW - list).max(0.0), y);
                    area = area.vertical_scroll_offset(top);
                }
                let out = area.show_rows(ui, ROW, p.items.len(), |ui, range| {
                    for k in range {
                        let it = &p.items[k];
                        let (r, resp) = ui.allocate_exact_size(vec2(w, ROW), Sense::click());
                        resp.widget_info(|| egui::WidgetInfo::selected(egui::accesskit::Role::ListBoxOption, true, k == p.cur, &it.n));
                        let marked = p.marks.contains(&it.n);
                        let q = ui.painter();
                        if k == p.cur && active {
                            q.rect_filled(r, 0.0, l.sel);
                        } else if k == p.cur {
                            q.rect(r, 0.0, l.bg, Stroke::new(1.0, l.ln), StrokeKind::Inside);
                        } else if resp.hovered() {
                            q.rect_filled(r, 0.0, l.bg);
                        }
                        let (tx, mu) = if marked { (l.dg, l.dg) } else { (l.tx, l.mu) };
                        let y = r.center().y;
                        icon(q, Pos2::new(r.left() + 20.0, y), it, l);
                        let (name, ext) = split(it);
                        let f = if marked { bold(14.0) } else { text(14.0) };
                        let clip = Rect::from_min_max(r.min, Pos2::new(ce - 8.0, r.bottom()));
                        q.with_clip_rect(clip.intersect(q.clip_rect())).text(Pos2::new(r.left() + 36.0, y), Align2::LEFT_CENTER, name, f, tx);
                        let small = || text(13.5);
                        let clip = Rect::from_min_max(Pos2::new(ce, r.top()), Pos2::new(cs - 68.0, r.bottom()));
                        q.with_clip_rect(clip.intersect(q.clip_rect())).text(Pos2::new(ce, y), Align2::LEFT_CENTER, ext, small(), mu);
                        if !it.dir {
                            q.text(Pos2::new(cs, y), Align2::RIGHT_CENTER, size(it.size, en), small(), mu);
                        }
                        if dates && it.n != ".." {
                            q.text(Pos2::new(right, y), Align2::RIGHT_CENTER, when(it.time), small(), mu);
                        }
                        if resp.double_clicked() {
                            click = Some((k, false, true));
                        } else if resp.clicked() {
                            click = Some((k, ui.input(|i| i.modifiers.command), false));
                        } else if resp.secondary_clicked() {
                            // Like in Total Commander, the right button marks.
                            click = Some((k, true, false));
                        }
                    }
                });
                ui.data_mut(|d| d.insert_temp(ui.scope_id().with("top"), out.state.offset().y));
            }
            // What is here, or what is marked
            let (r, _) = ui.allocate_exact_size(vec2(w, 28.0), Sense::hover());
            ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0, l.ln));
            let some = !p.marks.is_empty();
            let of = |d: bool| p.items.iter().filter(|i| i.n != ".." && i.dir == d && (!some || p.marks.contains(&i.n))).count();
            let sum: u64 = p.items.iter().filter(|i| !some || p.marks.contains(&i.n)).map(|i| i.size).sum();
            let s = if p.loading && p.items.is_empty() && p.error.is_none() {
                t("Se încarcă...", "Loading...").to_string()
            } else {
                format!("{}{}: {}  ·  {}: {}  ·  {}", if some { t("Selectate  ·  ", "Selected  ·  ") } else { "" }, t("Foldere", "Folders"), of(true), t("Fișiere", "Files"), of(false), size(sum, en))
            };
            ui.painter().text(Pos2::new(r.left() + 12.0, r.center().y), Align2::LEFT_CENTER, s, text(13.0), l.mu);
        });
        if let Some(s) = resort {
            let p = &mut self.panes[i];
            p.sort = s;
            let focus = p.items.get(p.cur).map(|x| x.n.clone());
            let up = p.items.first().is_some_and(|x| x.n == "..") as usize;
            order(&mut p.items[up..], s);
            p.cur = focus.and_then(|f| p.items.iter().position(|x| x.n == f)).unwrap_or(0);
            p.follow = true;
        }
        if let Some((k, mark, enter)) = click {
            self.act = i;
            self.panes[i].cur = k;
            if mark {
                self.panes[i].toggle(k);
            }
            if enter {
                self.enter();
            }
        }
        if let Some(root) = open {
            self.act = i;
            self.go(i, root, None);
        }
        if go_up {
            self.act = i;
            self.up();
        }
    }

    fn dialogs(&mut self, ui: &mut Ui, l: &Look, en: bool) {
        let t = |ro: &'static str, x: &'static str| if en { x } else { ro };
        let Some(mut d) = self.dlg.take() else { return };
        let fresh = std::mem::take(&mut self.fresh);
        let mut done = false; // answered with yes
        let mut second = false; // the other yes
        let mut close = false;
        let act = self.act;
        let m = egui::Modal::new(egui::Id::unique("files")).frame(card(l).inner_margin(Margin::same(24))).show(ui.ctx(), |ui| {
            ui.set_width(380.0);
            let title = |ui: &mut Ui, s: String| ui.label(RichText::new(s).font(bold(18.0)).color(l.tx));
            let note = |ui: &mut Ui, s: &str| {
                ui.add_space(8.0);
                ui.label(RichText::new(s).font(text(14.5)).color(l.mu));
            };
            let enter = !fresh && ui.input(|i| i.key_pressed(Key::Enter));
            let mut yes = (t("Bine", "OK"), true);
            match &mut d {
                Dlg::Mkdir(s) | Dlg::Rename(_, s) => {
                    let lab = title(ui, t("Nume", "Name").into());
                    ui.add_space(12.0);
                    let r = field(ui, l, s, 200).labelled_by(lab.id);
                    if fresh {
                        r.request_focus();
                    }
                    yes = (t("Salvează", "Save"), !s.trim().is_empty() && !s.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']));
                }
                Dlg::Delete(v) => {
                    title(ui, match (v.as_slice(), en) {
                        ([one], false) => format!("Ștergi {one}?"),
                        ([one], true) => format!("Delete {one}?"),
                        (v, false) if v.len() < 20 => format!("Ștergi {} elemente?", v.len()),
                        (v, false) => format!("Ștergi {} de elemente?", v.len()),
                        (v, true) => format!("Delete {} items?", v.len()),
                    });
                    if act == 1 {
                        note(ui, t("Se șterge definitiv de pe celălalt PC, nu merge în Coșul de reciclare.", "On the other PC it is deleted for good, not to the Recycle Bin."));
                    } else {
                        note(ui, t("Merge în Coșul de reciclare.", "It goes to the Recycle Bin."));
                    }
                    yes.0 = t("Șterge", "Delete");
                }
                Dlg::Clash(p) => {
                    title(ui, match (p.clashes, en) {
                        (1, false) => "Un fișier există deja, cu alt conținut.".into(),
                        (n, false) if n < 20 => format!("{n} fișiere există deja, cu alt conținut."),
                        (n, false) => format!("{n} de fișiere există deja, cu alt conținut."),
                        (1, true) => "One file already exists, with other content.".into(),
                        (n, true) => format!("{n} files already exist, with other content."),
                    });
                    yes.0 = t("Înlocuiește", "Replace");
                }
                Dlg::Error(e) => {
                    title(ui, t("Nu a mers", "It didn't work").into());
                    note(ui, &plain(e, en));
                }
            }
            ui.add_space(18.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                // Nothing that destroys something happens on a stray Enter.
                let safe = !matches!(d, Dlg::Clash(_));
                done = button(ui, l, yes.0, Kind::Main, yes.1).clicked() || enter && yes.1 && safe;
                if matches!(d, Dlg::Clash(_)) {
                    second = button(ui, l, t("Sari peste", "Skip"), Kind::Plain, true).clicked();
                }
                if !matches!(d, Dlg::Error(_)) {
                    close = button(ui, l, t("Renunță", "Cancel"), Kind::Plain, true).clicked();
                }
            });
        });
        if !(done || second) {
            if !close && !m.should_close() {
                self.dlg = Some(d);
            }
            return;
        }
        let p = &self.panes[act];
        let (side, base) = (p.side.clone(), p.path.clone());
        match d {
            Dlg::Mkdir(n) => self.work(move || Msg::Changed(side.mkdir(&join(&base, n.trim())))),
            Dlg::Rename(a, b) if a != b.trim() => self.work(move || Msg::Changed(side.rename(&join(&base, &a), &join(&base, b.trim())))),
            Dlg::Delete(v) => self.work(move || Msg::Changed(v.iter().try_for_each(|n| side.delete(&join(&base, n))))),
            Dlg::Clash(p) => self.start(*p, done),
            _ => {}
        }
    }

    fn demo(&mut self) {
        let f = |n: &str, size: u64, d: i64| Item { n: n.into(), dir: false, size, time: 1_798_000_000 - d * 91_000 };
        let g = |n: &str, d: i64| Item { n: n.into(), dir: true, size: 0, time: 1_798_000_000 - d * 91_000 };
        let v = [
            vec![g("..", 0), g("Poze", 4), f("Manual.pdf", 4_300_000, 24), f("Nremote-setup.exe", 35_400_000, 1), f("Poze vacanta.zip", 319_500_000, 6)],
            vec![g("..", 0), g("Desene", 18), g("Raft perete", 14), f("Backup.zip", 655_000_000, 6), f("Lista piese.xlsx", 38_000, 11), f("Notite.txt", 812, 3), f("Schema garaj.pdf", 1_100_000, 27)],
        ];
        for (i, v) in v.into_iter().enumerate() {
            let p = &mut self.panes[i];
            p.items = v;
            p.path = ["D:\\Transfer", "D:\\Proiecte"][i].into();
            p.drives = ["C:\\", "D:\\"].map(|r| Drive { root: r.into(), free: 96_000_000_000 * (2 - i as u64) }).to_vec();
            p.loading = false;
        }
        self.panes[1].marks = ["Backup.zip", "Notite.txt"].map(String::from).into();
        self.panes[1].cur = 5;
        let now = Instant::now();
        let p = Progress { file: "Backup.zip".into(), done: 262_000_000, total: 655_000_812, marks: vec![(now, 240_000_000), (now + Duration::from_secs(2), 262_000_000)] };
        self.job = Some(Job { p: Arc::new(Mutex::new(p)), stop: Default::default(), moving: false });
    }
}

impl Pane {
    fn toggle(&mut self, k: usize) {
        if let Some(i) = self.items.get(k).filter(|i| i.n != "..") {
            if !self.marks.remove(&i.n) {
                self.marks.insert(i.n.clone());
            }
        }
    }
}

fn icon(q: &egui::Painter, m: Pos2, i: &Item, l: &Look) {
    if i.n == ".." {
        let s = Stroke::new(1.5, l.mu);
        q.line(vec![m + vec2(6.0, -5.0), m + vec2(6.0, 1.5), m + vec2(-5.0, 1.5)], s);
        q.line(vec![m + vec2(-1.5, -2.0), m + vec2(-5.0, 1.5), m + vec2(-1.5, 5.0)], s);
        return;
    }
    if i.dir {
        q.rect_filled(Rect::from_min_size(m + vec2(-7.0, -6.0), vec2(7.0, 5.0)), CornerRadius::same(1), c(0xc98a0c));
        q.rect_filled(Rect::from_min_size(m + vec2(-7.0, -4.0), vec2(14.0, 10.0)), CornerRadius::same(2), c(0xe3a21a));
        return;
    }
    let col: Color32 = match split(i).1.to_lowercase().as_str() {
        "pdf" => c(0xc93a3a),
        "zip" | "rar" | "7z" | "iso" | "gz" => c(0xb27a10),
        "xls" | "xlsx" | "csv" | "ods" => c(0x1d8048),
        "doc" | "docx" | "odt" | "rtf" => c(0x2a62c9),
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "heic" | "bmp" | "svg" => c(0x1a8f7a),
        "mp4" | "mkv" | "avi" | "mov" | "mp3" | "wav" | "flac" => c(0x8a4bbf),
        "exe" | "msi" | "bat" | "cmd" | "apk" => c(0x0f56c4),
        _ => c(0x5b6b80),
    };
    let r = Rect::from_center_size(m, vec2(12.0, 14.0));
    q.rect_filled(r, CornerRadius::same(2), col);
    for y in [-2.5, 0.8] {
        q.line_segment([m + vec2(-3.0, y), m + vec2(3.0, y)], Stroke::new(1.3, Color32::WHITE));
    }
}

/// The copy in progress; true if it should stop.
fn progress(ui: &mut Ui, l: &Look, j: &Job, en: bool) -> bool {
    let t = |ro: &'static str, x: &'static str| if en { x } else { ro };
    let p = j.p.lock().unwrap();
    let part = if p.total == 0 { 1.0 } else { (p.done as f64 / p.total as f64).min(1.0) };
    let speed = match (p.marks.first(), p.marks.last()) {
        (Some(a), Some(b)) if b.0 > a.0 => (b.1 - a.1) as f64 / (b.0 - a.0).as_secs_f64(),
        _ => 0.0,
    };
    let mut info = format!("{:.0}%", part * 100.0);
    if speed > 1.0 {
        let left = (p.total.saturating_sub(p.done)) as f64 / speed;
        let left = if left < 60.0 { format!("{left:.0} s") } else if left < 3600.0 { format!("{:.0} min", (left / 60.0).ceil()) } else { format!("{:.0} h", (left / 3600.0).ceil()) };
        info += &format!("   {}/s   {left}", size(speed as u64, en));
    }
    let mut stop = false;
    card(l).inner_margin(Margin::symmetric(14, 0)).show(ui, |ui| {
        let size = vec2(ui.available_width(), 42.0);
        ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_size(size);
            let name = format!("{}: {}", if j.moving { t("Mutare", "Move") } else { t("Copiere", "Copy") }, p.file);
            let w = ui.available_width();
            ui.allocate_ui_with_layout(vec2(w * 0.32, 42.0), Layout::left_to_right(Align::Center), |ui| {
                ui.set_min_width(w * 0.32);
                ui.add(egui::Label::new(RichText::new(name).font(bold(14.0)).color(l.tx)).truncate());
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                stop = button(ui, l, t("Oprește", "Stop"), Kind::Quiet, !j.stop.load(Ordering::Relaxed)).clicked();
                ui.label(RichText::new(info).font(text(14.0)).color(l.mu));
                ui.add_space(6.0);
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
                ui.painter().rect_filled(r, CornerRadius::same(3), l.ln);
                let mut d = r;
                d.set_width(r.width() * part as f32);
                ui.painter().rect_filled(d, CornerRadius::same(3), l.ac);
            });
        });
    });
    stop
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_like_ncommander() {
        assert_eq!([size(204, false), size(14_540, false), size(15_728_640, true)], ["204 b", "14,20 k", "15.00 M"]);
        let i = |n: &str, dir| Item { n: n.into(), dir, size: n.len() as u64, time: 0 };
        assert_eq!((split(&i("a.b.zip", false)), split(&i(".git", false)), split(&i("x.y", true))), (("a.b", "zip"), (".git", ""), ("x.y", "")));
        let mut v = vec![i("b.txt", false), i("Zed", true), i("A.zip", false), i("alt", true)];
        order(&mut v, (Col::Name, false));
        assert_eq!(v.iter().map(|x| x.n.as_str()).collect::<Vec<_>>(), ["alt", "Zed", "A.zip", "b.txt"]);
        order(&mut v, (Col::Ext, true));
        assert_eq!(v[2].n, "A.zip");
    }
}

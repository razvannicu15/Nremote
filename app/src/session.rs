//! Lives beside the engine's desktop window: gives it the PC's name and our icon,
//! and adds the "Files" button to it. The engine's own file transfer, from its
//! menu, opens ours instead.

use std::{
    ptr::{null, null_mut},
    sync::{Mutex, atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering}},
    time::{Duration, Instant},
};

use anyhow::{Result, bail};
use windows_sys::{
    Win32::{
        Foundation::{CloseHandle, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::{Dwm::*, Gdi::*},
        System::{LibraryLoader::GetModuleHandleW, Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, QueryFullProcessImageNameW, TerminateProcess}},
        UI::{Accessibility::{HWINEVENTHOOK, SetWinEventHook}, HiDpi::*, WindowsAndMessaging::*},
    },
    core::BOOL,
};

static HOVER: AtomicBool = AtomicBool::new(false);
static CLICK: AtomicBool = AtomicBool::new(false);
static FONT: AtomicIsize = AtomicIsize::new(0);
/// Set by the hook: something of the engine has just changed.
static NEWS: AtomicBool = AtomicBool::new(true);
/// The engine's process, once its desktop window is known.
static PID: AtomicU32 = AtomicU32::new(0);
/// Its new windows, kept transparent until it is clear what they are.
static NEW: Mutex<Vec<(isize, Instant)>> = Mutex::new(vec![]);
static ENGLISH: AtomicBool = AtomicBool::new(false);

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

unsafe extern "system" fn each(h: HWND, p: LPARAM) -> BOOL {
    unsafe {
        let v = &mut *(p as *mut Vec<(HWND, String)>);
        let mut b = [0u16; 256];
        let n = GetWindowTextW(h, b.as_mut_ptr(), 256);
        if n > 0 && IsWindowVisible(h) != 0 {
            v.push((h, String::from_utf16_lossy(&b[..n as usize])));
        }
    }
    1
}

fn class_of(h: HWND) -> String {
    let mut b = [0u16; 64];
    let n = unsafe { GetClassNameW(h, b.as_mut_ptr(), 64) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

fn pid_of(h: HWND) -> u32 {
    let mut p = 0;
    unsafe { GetWindowThreadProcessId(h, &mut p) };
    p
}

/// Transparent and off the taskbar, or back to normal. Unlike hiding, this holds
/// whatever the engine does next, so nothing flashes.
fn ghost(h: HWND, on: bool) {
    unsafe {
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
        if on {
            SetWindowLongPtrW(h, GWL_EXSTYLE, (ex & !WS_EX_APPWINDOW | WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT) as isize);
            SetLayeredWindowAttributes(h, 0, 0, LWA_ALPHA);
        } else {
            SetLayeredWindowAttributes(h, 0, 255, LWA_ALPHA);
            SetWindowLongPtrW(h, GWL_EXSTYLE, (ex & !(WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT)) as isize);
        }
    }
}

/// The engine's own main window; it only gets in the way here.
const HOME: &str = "FLUTTER_RUNNER_WIN32_WINDOW";
/// Its other windows: desktops, file transfers.
const MULTI: &str = "RustdeskMultiWindow";

unsafe extern "system" fn hook(_: HWINEVENTHOOK, e: u32, h: HWND, obj: i32, _: i32, _: u32, _: u32) {
    if obj != 0 || h.is_null() || pid_of(h) != PID.load(Ordering::Relaxed) {
        return;
    }
    match class_of(h).as_str() {
        HOME => ghost(h, true),
        MULTI => {
            if e == EVENT_OBJECT_CREATE {
                ghost(h, true);
                NEW.lock().unwrap().push((h as isize, Instant::now()));
            }
            NEWS.store(true, Ordering::Relaxed);
        }
        _ => {}
    }
}

/// Many programs share that window class: only the engine's are meant.
fn is_engine(h: HWND) -> bool {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid_of(h));
        if p.is_null() {
            return false;
        }
        let (mut b, mut n) = ([0u16; 512], 512u32);
        let ok = QueryFullProcessImageNameW(p, 0, b.as_mut_ptr(), &mut n) != 0;
        CloseHandle(p);
        ok && String::from_utf16_lossy(&b[..n as usize]).to_lowercase().ends_with("\\rustdesk\\rustdesk.exe")
    }
}

unsafe extern "system" fn home_hook(_: HWINEVENTHOOK, _: u32, h: HWND, obj: i32, _: i32, _: u32, _: u32) {
    if obj == 0 && !h.is_null() && class_of(h) == HOME && is_engine(h) {
        ghost(h, true);
    }
}

unsafe extern "system" fn any_home(h: HWND, _: LPARAM) -> BOOL {
    if class_of(h) == HOME && is_engine(h) {
        ghost(h, true);
    }
    1
}

/// From the icon near the clock, all the time: the engine's main window and the one
/// that it shows on a PC someone is connected to. The thread must handle messages.
pub fn keep_engine_out_of_sight() {
    unsafe {
        SetWinEventHook(EVENT_OBJECT_CREATE, EVENT_OBJECT_SHOW, null_mut(), Some(home_hook), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        EnumWindows(Some(any_home), 0);
    }
}

unsafe extern "system" fn each_home(h: HWND, p: LPARAM) -> BOOL {
    if pid_of(h) == p as u32 && class_of(h) == HOME {
        ghost(h, true);
    }
    1
}

fn windows() -> Vec<(HWND, String)> {
    let mut v: Vec<(HWND, String)> = vec![];
    unsafe { EnumWindows(Some(each), &mut v as *mut _ as LPARAM) };
    v
}

unsafe extern "system" fn button(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let dc = BeginPaint(h, &mut ps);
                let mut r: RECT = std::mem::zeroed();
                GetClientRect(h, &mut r);
                // The accent of the window, darker under the mouse (as BGR).
                let b = CreateSolidBrush(if HOVER.load(Ordering::Relaxed) { 0x009c430b } else { 0x00c4560f });
                FillRect(dc, &r, b);
                DeleteObject(b);
                SetBkMode(dc, TRANSPARENT as _);
                SetTextColor(dc, 0x00ffffff);
                let old = SelectObject(dc, FONT.load(Ordering::Relaxed) as _);
                let s = wide(label());
                DrawTextW(dc, s.as_ptr(), -1, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                SelectObject(dc, old);
                EndPaint(h, &ps);
                0
            }
            // Never takes the keyboard from the desktop.
            WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
            WM_LBUTTONUP => {
                CLICK.store(true, Ordering::Relaxed);
                0
            }
            WM_SETCURSOR => {
                SetCursor(LoadCursorW(null_mut(), IDC_HAND));
                1
            }
            _ => DefWindowProcW(h, m, w, l),
        }
    }
}

fn label() -> &'static str {
    if ENGLISH.load(Ordering::Relaxed) { "Files" } else { "Fișiere" }
}

/// Where the button goes: (left, top, width, height), or nowhere now.
fn place(engine: HWND) -> Option<(i32, i32, i32, i32)> {
    unsafe {
        if IsIconic(engine) != 0 {
            return None;
        }
        let k = GetDpiForWindow(engine).max(96) as f32 / 96.0;
        let px = |v: f32| (v * k).round() as i32;
        let mut r: RECT = std::mem::zeroed();
        GetClientRect(engine, &mut r);
        let mut o = POINT { x: 0, y: 0 };
        ClientToScreen(engine, &mut o);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(MonitorFromWindow(engine, MONITOR_DEFAULTTONEAREST), &mut mi);
        let m = mi.rcMonitor;
        let full = o.x <= m.left && o.y <= m.top && o.x + r.right >= m.right && o.y + r.bottom >= m.bottom;
        let (w, h) = (px(76.0), px(22.0));
        if full {
            // Only near the top edge, beside the engine's own bar.
            let mut c = POINT { x: 0, y: 0 };
            GetCursorPos(&mut c);
            if c.y > m.top + px(90.0) || c.x < m.left || c.x >= m.right {
                return None;
            }
            return Some(((m.left + m.right) / 2 + px(150.0), m.top + px(8.0), px(88.0), px(32.0)));
        }
        // In the title bar, left of the window's own four buttons.
        let x = o.x + r.right - px(124.0) - w;
        (r.right > px(420.0)).then_some((x, o.y + px(4.0), w, h))
    }
}

pub fn run(port: &str, id: &str, name: &str) -> Result<()> {
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    ENGLISH.store(crate::ui::english(), Ordering::Relaxed);
    let ours = format!("{name} - Nremote");
    let theirs = format!("127.0.0.1:{port}");
    let mut pid = 0u32;
    let files = || {
        let _ = std::process::Command::new(std::env::current_exe()?).args(["files", id, name]).spawn()?;
        anyhow::Ok(())
    };
    unsafe {
        let inst = GetModuleHandleW(null());
        // Resource 1 of this program is its icon.
        let icon = LoadImageW(inst, 1 as _, IMAGE_ICON, 32, 32, LR_SHARED);
        let class = wide("NremoteFiles");
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(button);
        wc.hInstance = inst;
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc);
        let b = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST, class.as_ptr(), wide(label()).as_ptr(), WS_POPUP, 0, 0, 10, 10, null_mut(), null_mut(), inst, null());
        if b.is_null() {
            bail!("no button");
        }
        let round = DWMWCP_ROUNDSMALL;
        DwmSetWindowAttribute(b, DWMWA_WINDOW_CORNER_PREFERENCE as u32, &round as *const _ as _, 4);

        let (start, mut scan) = (Instant::now(), Instant::now() - Duration::from_secs(9));
        let mut engine: HWND = null_mut();
        let mut at = None;
        let mut current = false;
        let mut closed: Vec<isize> = vec![];
        loop {
            let mut m: MSG = std::mem::zeroed();
            while PeekMessageW(&mut m, null_mut(), 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&m);
            }
            if CLICK.swap(false, Ordering::Relaxed) {
                files()?;
            }
            if NEWS.swap(false, Ordering::Relaxed) || scan.elapsed() > Duration::from_millis(350) {
                scan = Instant::now();
                let all = windows();
                for (h, t) in all.iter().filter(|(_, t)| t.contains(&theirs) && t.contains("RustDesk")) {
                    if t.contains("File Transfer") {
                        // One click there is one window here.
                        if !closed.contains(&(*h as isize)) {
                            closed.push(*h as isize);
                            ghost(*h, true);
                            files()?;
                        }
                        PostMessageW(*h, WM_CLOSE, 0, 0);
                    } else if t.contains("Remote Desktop") {
                        engine = *h;
                        if pid == 0 {
                            pid = pid_of(*h);
                            PID.store(pid, Ordering::Relaxed);
                            EnumWindows(Some(each_home), pid as LPARAM);
                            for (a, b) in [(EVENT_OBJECT_CREATE, EVENT_OBJECT_SHOW), (EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE)] {
                                SetWinEventHook(a, b, null_mut(), Some(hook), pid, 0, WINEVENT_OUTOFCONTEXT);
                            }
                        }
                        SetWindowTextW(*h, wide(&ours).as_ptr());
                        for size in [ICON_SMALL, ICON_BIG] {
                            SendMessageTimeoutW(*h, WM_SETICON, size as usize, icon as isize, SMTO_ABORTIFHUNG, 300, null_mut());
                        }
                    }
                }
                // Another desktop gets visible as soon as its name shows that it is one;
                // anything unknown after a moment too.
                NEW.lock().unwrap().retain(|(h, t)| {
                    let (h, mut b) = (*h as HWND, [0u16; 256]);
                    let n = GetWindowTextW(h, b.as_mut_ptr(), 256).max(0) as usize;
                    let title = String::from_utf16_lossy(&b[..n]);
                    if IsWindow(h) == 0 || title.contains("File Transfer") {
                        return false;
                    }
                    let known = title.contains("Remote Desktop") || title.ends_with(" - Nremote");
                    if known || t.elapsed() > Duration::from_millis(1500) {
                        ghost(h, false);
                        return false;
                    }
                    true
                });
                if engine.is_null() && start.elapsed() > Duration::from_secs(60) {
                    return Ok(());
                }
                // In tabs, the window may show another PC now.
                current = all.iter().any(|(h, t)| *h == engine && *t == ours);
            }
            if !engine.is_null() {
                // The engine has a main window of its own, which it opens when a desktop
                // closes. Nobody needs it here: hidden, and with the last desktop the
                // engine's window program ends too.
                let gone = IsWindow(engine) == 0 || IsWindowVisible(engine) == 0;
                let (mut home, mut desktops) = (vec![], 0);
                for (h, t) in windows() {
                    if pid_of(h) != pid || h == engine {
                        continue;
                    }
                    if t.ends_with(" - Nremote") || t.contains("Remote Desktop") {
                        desktops += 1;
                    } else if t == "RustDesk" || t.ends_with(" - RustDesk") && !t.contains("127.0.0.1") {
                        home.push(h);
                    }
                }
                for h in home {
                    ShowWindow(h, SW_HIDE);
                }
                if gone {
                    if desktops == 0 {
                        let p = OpenProcess(PROCESS_TERMINATE, 0, pid);
                        if !p.is_null() {
                            TerminateProcess(p, 0);
                            CloseHandle(p);
                        }
                    }
                    return Ok(());
                }
            }
            let front = GetForegroundWindow();
            let want = if current && (front == engine || front == b) { place(engine) } else { None };
            if want != at {
                match want {
                    Some((x, y, w, h)) => {
                        let old = FONT.swap(CreateFontW(-(h * 6 / 10).min(h - 6), 0, 0, 0, FW_SEMIBOLD as i32, 0, 0, 0, DEFAULT_CHARSET as u32, OUT_DEFAULT_PRECIS as u32, CLIP_DEFAULT_PRECIS as u32, CLEARTYPE_QUALITY as u32, 0, wide("Segoe UI").as_ptr()) as isize, Ordering::Relaxed);
                        if old != 0 {
                            DeleteObject(old as _);
                        }
                        SetWindowPos(b, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
                        InvalidateRect(b, null(), 0);
                    }
                    None => {
                        ShowWindow(b, SW_HIDE);
                    }
                }
                at = want;
            }
            let mut c = POINT { x: 0, y: 0 };
            GetCursorPos(&mut c);
            let over = at.is_some_and(|(x, y, w, h)| c.x >= x && c.x < x + w && c.y >= y && c.y < y + h);
            if HOVER.swap(over, Ordering::Relaxed) != over {
                InvalidateRect(b, null(), 0);
            }
            MsgWaitForMultipleObjects(0, null(), 0, if at.is_some() { 25 } else { 80 }, QS_ALLINPUT);
        }
    }
}

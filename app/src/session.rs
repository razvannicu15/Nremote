//! Lives beside the engine's desktop window: gives it the PC's name and our icon,
//! and adds the "Files" button to it. The engine's own file transfer, from its
//! menu, opens ours instead.

use std::{
    ptr::{null, null_mut},
    sync::atomic::{AtomicBool, AtomicIsize, Ordering},
    time::{Duration, Instant},
};

use anyhow::{Result, bail};
use windows_sys::{
    Win32::{
        Foundation::{CloseHandle, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::{Dwm::*, Gdi::*},
        System::{LibraryLoader::GetModuleHandleW, Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess}},
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
    core::BOOL,
};

static HOVER: AtomicBool = AtomicBool::new(false);
static CLICK: AtomicBool = AtomicBool::new(false);
static FONT: AtomicIsize = AtomicIsize::new(0);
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
        loop {
            let mut m: MSG = std::mem::zeroed();
            while PeekMessageW(&mut m, null_mut(), 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&m);
            }
            if CLICK.swap(false, Ordering::Relaxed) {
                files()?;
            }
            if scan.elapsed() > Duration::from_millis(350) {
                scan = Instant::now();
                let all = windows();
                for (h, t) in all.iter().filter(|(_, t)| t.contains(&theirs) && t.contains("RustDesk")) {
                    if t.contains("File Transfer") {
                        PostMessageW(*h, WM_CLOSE, 0, 0);
                        files()?;
                        // One click there is one window here.
                        std::thread::sleep(Duration::from_millis(600));
                    } else if t.contains("Remote Desktop") {
                        engine = *h;
                        GetWindowThreadProcessId(*h, &mut pid);
                        SetWindowTextW(*h, wide(&ours).as_ptr());
                        for size in [ICON_SMALL, ICON_BIG] {
                            SendMessageTimeoutW(*h, WM_SETICON, size as usize, icon as isize, SMTO_ABORTIFHUNG, 300, null_mut());
                        }
                    }
                }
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
                    let mut p = 0;
                    GetWindowThreadProcessId(h, &mut p);
                    if p != pid || h == engine {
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

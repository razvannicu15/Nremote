//! The icon near the clock. The window's X only hides it here; the icon also says
//! when someone is connected to this PC.

use std::{
    ptr::{null, null_mut},
    sync::{Mutex, atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering}},
};

use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::{Shell::*, WindowsAndMessaging::*},
};

static MAIN: AtomicIsize = AtomicIsize::new(0);
static TRAY: AtomicIsize = AtomicIsize::new(0);
static HIDDEN: AtomicBool = AtomicBool::new(false);
static RESTARTED: AtomicU32 = AtomicU32::new(0);
static GUESTS: Mutex<Vec<String>> = Mutex::new(vec![]);

const ICON_MSG: u32 = WM_APP;
const SHOW: u32 = WM_APP + 1;
const NEWS: u32 = WM_APP + 2;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn t(ro: &str, en: &str) -> String {
    if crate::ui::english() { en.into() } else { ro.into() }
}

fn put(to: &mut [u16], s: &str) {
    let n = to.len() - 1;
    for (a, b) in to[..n].iter_mut().zip(s.encode_utf16()) {
        *a = b;
    }
}

/// `arrived`: also says so in a notification.
unsafe fn icon(h: HWND, what: u32, arrived: bool) {
    unsafe {
        let mut d: NOTIFYICONDATAW = std::mem::zeroed();
        d.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        d.hWnd = h;
        d.uID = 1;
        d.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        d.uCallbackMessage = ICON_MSG;
        let g = GUESTS.lock().unwrap().join(", ");
        // Resources of this program: 1 = icon, 2 = the same with a dot.
        let res = if g.is_empty() { 1 } else { 2 };
        d.hIcon = LoadImageW(GetModuleHandleW(null()), res as _, IMAGE_ICON, GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON), LR_SHARED) as _;
        let tip = if g.is_empty() { "Nremote".into() } else { format!("Nremote, {} {g}", t("conectat acum:", "connected now:")) };
        put(&mut d.szTip, &tip);
        if arrived {
            d.uFlags |= NIF_INFO;
            d.dwInfoFlags = NIIF_NONE | NIIF_NOSOUND;
            put(&mut d.szInfoTitle, "Nremote");
            put(&mut d.szInfo, &format!("{} {g}", t("Conectat la acest PC:", "Connected to this PC:")));
        }
        Shell_NotifyIconW(what, &d);
    }
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            ICON_MSG if l as u32 == WM_LBUTTONUP => show(),
            ICON_MSG if l as u32 == WM_RBUTTONUP => {
                let menu = CreatePopupMenu();
                AppendMenuW(menu, MF_STRING, 1, wide(&t("Deschide", "Open")).as_ptr());
                AppendMenuW(menu, MF_STRING, 2, wide(&t("Ieșire", "Exit")).as_ptr());
                SetMenuDefaultItem(menu, 1, 0);
                let mut c = POINT { x: 0, y: 0 };
                GetCursorPos(&mut c);
                // Without this the menu would stay open after a click elsewhere.
                SetForegroundWindow(h);
                let k = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, c.x, c.y, 0, h, null());
                DestroyMenu(menu);
                match k {
                    1 => show(),
                    2 => leave(),
                    _ => {}
                }
            }
            SHOW => show(),
            NEWS => icon(h, NIM_MODIFY, w == 1),
            WM_TIMER => {
                // The window shows itself once while it starts.
                let main = MAIN.load(Ordering::SeqCst) as HWND;
                if HIDDEN.load(Ordering::SeqCst) && IsWindowVisible(main) != 0 {
                    ShowWindow(main, SW_HIDE);
                }
            }
            m if m != 0 && m == RESTARTED.load(Ordering::SeqCst) => icon(h, NIM_ADD, false),
            _ => return DefWindowProcW(h, m, w, l),
        }
        0
    }
}

pub fn start(main: isize, hidden: bool) {
    MAIN.store(main, Ordering::SeqCst);
    HIDDEN.store(hidden, Ordering::SeqCst);
    std::thread::spawn(|| unsafe {
        // The engine keeps to one icon per user by holding this name. We hold it, so
        // its icon never appears, not even for a moment.
        windows_sys::Win32::System::Threading::CreateMutexW(null(), 0, wide("Local\\RustDesk_tray").as_ptr());
        let class = wide("NremoteTray");
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(proc);
        wc.hInstance = GetModuleHandleW(null());
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc);
        // Explorer asks for the icons again after it restarts.
        RESTARTED.store(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()), Ordering::SeqCst);
        let h = CreateWindowExW(WS_EX_TOOLWINDOW, class.as_ptr(), null(), WS_POPUP, 0, 0, 0, 0, null_mut(), null_mut(), wc.hInstance, null());
        TRAY.store(h as isize, Ordering::SeqCst);
        icon(h, NIM_ADD, false);
        crate::session::keep_engine_out_of_sight();
        SetTimer(h, 1, 150, None);
        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            DispatchMessageW(&m);
        }
    });
}

/// If the program already runs, shows its window (unless `quiet`).
pub fn already_there(quiet: bool) -> bool {
    unsafe {
        let h = FindWindowW(wide("NremoteTray").as_ptr(), null());
        if h.is_null() {
            return false;
        }
        if !quiet {
            AllowSetForegroundWindow(u32::MAX);
            PostMessageW(h, SHOW, 0, 0);
        }
        true
    }
}

fn show() {
    HIDDEN.store(false, Ordering::SeqCst);
    let main = MAIN.load(Ordering::SeqCst) as HWND;
    unsafe {
        ShowWindow(main, if IsIconic(main) != 0 { SW_RESTORE } else { SW_SHOW });
        SetForegroundWindow(main);
    }
}

pub fn hide() {
    HIDDEN.store(true, Ordering::SeqCst);
    unsafe { ShowWindow(MAIN.load(Ordering::SeqCst) as HWND, SW_HIDE) };
}

pub fn hidden() -> bool {
    HIDDEN.load(Ordering::SeqCst)
}

pub fn guests(now: &[String]) {
    let mut g = GUESTS.lock().unwrap();
    if *g == now {
        return;
    }
    let arrived = now.iter().any(|n| !g.contains(n));
    *g = now.to_vec();
    drop(g);
    unsafe { PostMessageW(TRAY.load(Ordering::SeqCst) as HWND, NEWS, arrived as usize, 0) };
}

/// Ends the window and its icon; the service goes on.
pub fn leave() -> ! {
    unsafe { icon(TRAY.load(Ordering::SeqCst) as HWND, NIM_DELETE, false) };
    std::process::exit(0)
}

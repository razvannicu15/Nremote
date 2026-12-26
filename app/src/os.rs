//! Everything that depends on the operating system.

use std::{
    net::{IpAddr, Ipv4Addr, UdpSocket},
    path::PathBuf,
    process::Command,
    time::Duration,
};

use anyhow::{Result, bail};

pub const ENGINE_PORT: u16 = 21118;
/// Raised when the engine's settings below change.
pub const ENGINE_SETUP: u32 = 2;

pub fn data_dir() -> PathBuf {
    match std::env::var_os("ProgramData") {
        Some(d) => PathBuf::from(d).join("Nremote"),
        None => std::env::temp_dir().join("Nremote"),
    }
}

pub fn engine() -> PathBuf {
    std::env::var_os("ProgramFiles").map(PathBuf::from).unwrap_or_default().join("RustDesk").join("rustdesk.exe")
}

pub fn pc_name() -> String {
    std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")).unwrap_or_else(|_| "PC".into())
}

/// Small log beside the state; starts over at 1 MB.
pub fn log(s: &str) {
    use std::io::Write;
    let f = data_dir().join("nremote.log");
    if std::fs::metadata(&f).is_ok_and(|m| m.len() > 1 << 20) {
        let _ = std::fs::rename(&f, f.with_extension("old.log"));
    }
    if let Ok(mut o) = std::fs::OpenOptions::new().create(true).append(true).open(f) {
        let _ = writeln!(o, "{} {s}", crate::state::now());
    }
}

/// A command without a console window flashing by.
pub fn quiet(program: impl AsRef<std::ffi::OsStr>, args: &[&str]) -> std::io::Result<std::process::Output> {
    let mut c = Command::new(program);
    c.args(args);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000);
    c.output()
}

pub fn macs() -> Vec<String> {
    let mut v: Vec<String> = mac_address::MacAddressIterator::new()
        .map(|i| i.map(|m| m.bytes()).filter(|b| *b != [0; 6]).map(|b| b.map(|x| format!("{x:02X}")).join(":")).collect())
        .unwrap_or_default();
    v.sort();
    v.dedup();
    v
}

fn parse_mac(s: &str) -> Option<[u8; 6]> {
    let v: Vec<u8> = s.split(':').map(|x| u8::from_str_radix(x, 16)).collect::<Result<_, _>>().ok()?;
    v.try_into().ok()
}

/// The update closes this window; a small helper opens it again at the end.
pub fn reopen_after_update(hidden: bool) {
    #[cfg(windows)]
    if let Ok(exe) = std::env::current_exe() {
        let s = format!(
            "Start-Sleep 8; for ($i = 0; $i -lt 90 -and (Get-Process nremote-update* -ErrorAction SilentlyContinue); $i++) {{ Start-Sleep 2 }}; Start-Sleep 2; Start-Process '{}'{}",
            exe.to_string_lossy().replace('\'', "''"),
            if hidden { " tray" } else { "" }
        );
        let mut c = Command::new("powershell");
        c.args(["-NoProfile", "-NonInteractive", "-Command", &s]);
        std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000);
        let _ = c.spawn();
    }
}

/// Brings a window of ours to the front; false if there is none.
pub fn show_window(title: &str) -> bool {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let w: Vec<u16> = title.encode_utf16().chain([0]).collect();
        let h = FindWindowW(std::ptr::null(), w.as_ptr());
        if !h.is_null() {
            if IsIconic(h) != 0 {
                ShowWindow(h, SW_RESTORE);
            }
            SetForegroundWindow(h);
            return true;
        }
    }
    let _ = title;
    false
}

/// This user's settings of the engine: every PC in its own window, and no offers
/// to update it (Nremote brings the version that was tested).
pub fn prepare_engine_viewer() {
    let Some(d) = std::env::var_os("APPDATA") else { return };
    let f = PathBuf::from(d).join("RustDesk").join("config").join("RustDesk_local.toml");
    let old = std::fs::read_to_string(&f).unwrap_or_default();
    let new = with_options(&old, &[("enable-open-new-connections-in-tabs", "N"), ("enable-check-update", "N")]);
    if new != old {
        let _ = std::fs::create_dir_all(f.parent().unwrap());
        let _ = std::fs::write(f, new);
    }
}

/// Sets keys in the [options] table of a TOML text, leaving the rest alone.
fn with_options(text: &str, set: &[(&str, &str)]) -> String {
    let mine = |l: &str| set.iter().any(|(k, _)| l.trim_start().trim_start_matches(['\'', '"']).strip_prefix(k).is_some_and(|r| r.trim_start_matches(['\'', '"']).trim_start().starts_with('=')));
    let mut out: Vec<String> = text.lines().filter(|l| !mine(l)).map(String::from).collect();
    let at = match out.iter().position(|l| l.trim() == "[options]") {
        Some(i) => i + 1,
        None => {
            out.push("[options]".into());
            out.len()
        }
    };
    out.splice(at..at, set.iter().map(|(k, v)| format!("{k} = '{v}'")));
    out.join("\n") + "\n"
}

/// Lets the network cards wake this PC (the Windows side; the BIOS has its own
/// switch). Says what each card answered.
#[cfg(windows)]
pub fn allow_wake() -> String {
    const SCRIPT: &str = "Get-NetAdapter -Physical | ForEach-Object { \
        $n = $_; \
        $p = $n | Get-NetAdapterPowerManagement -ErrorAction SilentlyContinue; \
        if ($p -and $p.WakeOnMagicPacket -eq 'Disabled') { $n | Set-NetAdapterPowerManagement -WakeOnMagicPacket Enabled -ErrorAction SilentlyContinue }; \
        powercfg /deviceenablewake $n.InterfaceDescription | Out-Null; \
        $p = $n | Get-NetAdapterPowerManagement -ErrorAction SilentlyContinue; \
        $n.InterfaceDescription + ' [' + $n.PhysicalMediaType + ', ' + $n.Status + '] ' + $p.WakeOnMagicPacket }";
    match quiet("powershell", &["-NoProfile", "-NonInteractive", "-Command", SCRIPT]) {
        Ok(o) => String::from_utf8_lossy(&o.stdout).trim().replace("\r\n", "; "),
        Err(e) => e.to_string(),
    }
}

/// Wake-on-LAN packet for each address, to the whole local network.
pub fn wake(macs: &[String]) -> Result<()> {
    let probe = UdpSocket::bind("0.0.0.0:0")?;
    let own = probe.connect("1.1.1.1:53").and_then(|_| probe.local_addr()).ok().map(|a| a.ip());
    let mut to = vec![Ipv4Addr::BROADCAST];
    if let Some(IpAddr::V4(ip)) = own {
        let o = ip.octets();
        to.push(Ipv4Addr::new(o[0], o[1], o[2], 255));
    }
    let s = UdpSocket::bind((own.unwrap_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED)), 0))?;
    s.set_broadcast(true)?;
    let mut sent = 0;
    for m in macs.iter().take(32).filter_map(|m| parse_mac(m)) {
        let mut p = vec![0xFF; 6];
        (0..16).for_each(|_| p.extend_from_slice(&m));
        for _ in 0..3 {
            sent += to.iter().filter(|a| s.send_to(&p, (**a, 9)).is_ok()).count();
        }
    }
    if sent == 0 {
        bail!("nothing sent");
    }
    Ok(())
}

/// Lid closed on mains power: 0 = do nothing. Returns the setting to put back.
pub fn lid(stay: bool, old: Option<u32>) -> Option<u32> {
    const ARGS: [&str; 3] = ["SCHEME_CURRENT", "SUB_BUTTONS", "LIDACTION"];
    let set = |v: u32| {
        let _ = quiet("powercfg", &["/setacvalueindex", ARGS[0], ARGS[1], ARGS[2], &v.to_string()]);
        let _ = quiet("powercfg", &["/setactive", ARGS[0]]);
    };
    if !stay {
        if let Some(v) = old {
            set(v);
        }
        return None;
    }
    let cur = old.or_else(|| {
        // The last two numbers are "on mains" and "on battery", in any language.
        let o = quiet("powercfg", &["/qh", ARGS[0], ARGS[1], ARGS[2]]).ok()?;
        let t = String::from_utf8_lossy(&o.stdout).to_string();
        let hex: Vec<u32> = t.split("0x").skip(1).filter_map(|x| u32::from_str_radix(x.get(..8)?, 16).ok()).collect();
        hex.len().checked_sub(2).map(|i| hex[i])
    });
    if cur.is_some() {
        set(0);
    }
    cur
}

/// Keeps the PC on while someone works on it, or always on mains if so chosen.
/// The request belongs to a thread, so it has one of its own.
pub fn stay_awake(want: impl Fn() -> (bool, bool, bool) + Send + 'static) {
    std::thread::spawn(move || {
        let mut last = None;
        loop {
            let (busy, stay, woke) = want();
            let now = (busy, woke || stay && on_mains());
            if last != Some(now) {
                request_awake(now.0, now.0 || now.1);
                last = Some(now);
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    });
}

#[cfg(windows)]
fn on_mains() -> bool {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut s: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
    // 0 = on battery; anything else (also "unknown", a desktop) counts as mains.
    unsafe { GetSystemPowerStatus(&mut s) != 0 && s.ACLineStatus != 0 }
}

#[cfg(windows)]
fn request_awake(display: bool, system: bool) {
    use windows_sys::Win32::System::Power::{ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState};
    let f = ES_CONTINUOUS | if system { ES_SYSTEM_REQUIRED } else { 0 } | if display { ES_DISPLAY_REQUIRED } else { 0 };
    unsafe { SetThreadExecutionState(f) };
}

#[cfg(not(windows))]
fn on_mains() -> bool {
    true
}
#[cfg(not(windows))]
fn request_awake(_: bool, _: bool) {}

#[cfg(windows)]
pub fn message(s: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
    let w = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    unsafe { MessageBoxW(std::ptr::null_mut(), w(s).as_ptr(), w("Nremote").as_ptr(), MB_OK | MB_ICONERROR) };
}
#[cfg(not(windows))]
pub fn message(s: &str) {
    eprintln!("{s}");
}

/// The engine shows its own icon near the clock, also at every connection.
/// Only Nremote should be seen, so that part (and nothing else) is closed.
pub fn hide_engine_icon() {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    std::thread::spawn(|| {
        let mut s = System::new();
        let what = ProcessRefreshKind::nothing().with_cmd(UpdateKind::OnlyIfNotSet);
        loop {
            s.refresh_processes_specifics(ProcessesToUpdate::All, true, what);
            for p in s.processes().values() {
                if p.name().eq_ignore_ascii_case("rustdesk.exe") && p.cmd().iter().any(|a| a == "--tray") {
                    p.kill();
                }
            }
            std::thread::sleep(Duration::from_secs(4));
        }
    });
}

/// The engine answers only to this PC itself, with a long password; nothing
/// goes through its makers' servers.
pub fn set_up_engine(password: &str) -> Result<()> {
    let e = engine();
    for _ in 0..60 {
        if e.exists() {
            break;
        }
        std::thread::sleep(Duration::from_secs(2));
    }
    let opts = [
        ("custom-rendezvous-server", "127.0.0.1"),
        ("relay-server", "127.0.0.1"),
        ("direct-server", "Y"),
        ("direct-access-port", "21118"),
        ("whitelist", "127.0.0.1,::1"),
        ("verification-method", "use-permanent-password"),
        ("approve-mode", "password"),
        // Its little window is replaced by our icon near the clock.
        ("allow-hide-cm", "Y"),
        ("enable-lan-discovery", "N"),
        ("allow-auto-update", "N"),
        ("allow-remote-config-modification", "N"),
        ("enable-tunnel", "N"),
        ("stop-service", ""),
    ];
    // Right after installing, the engine needs a moment before it takes settings.
    for _ in 0..30 {
        for (k, v) in opts {
            quiet(&e, &["--option", k, v])?;
        }
        quiet(&e, &["--password", password])?;
        let ok = |k: &str, v: &str| quiet(&e, &["--option", k]).is_ok_and(|o| String::from_utf8_lossy(&o.stdout).trim() == v);
        if ok("whitelist", "127.0.0.1,::1") && ok("direct-server", "Y") && ok("allow-hide-cm", "Y") && ok("custom-rendezvous-server", "127.0.0.1") {
            return Ok(());
        }
        std::thread::sleep(Duration::from_secs(4));
    }
    bail!("the engine didn't take its settings")
}

#[cfg(test)]
mod tests {
    #[test]
    fn engine_options() {
        let set = [("a-b", "N")];
        assert_eq!(super::with_options("", &set), "[options]\na-b = 'N'\n");
        let t = "remote_id = 'x'\n\n[options]\nz = '1'\na-b = 'Y'\n\n[ui_flutter]\nq = 'a-b'\n";
        let u = super::with_options(t, &set);
        assert_eq!(u, "remote_id = 'x'\n\n[options]\na-b = 'N'\nz = '1'\n\n[ui_flutter]\nq = 'a-b'\n");
        assert_eq!(super::with_options(&u, &set), u);
    }

    #[test]
    fn mac() {
        assert_eq!(super::parse_mac("01:23:45:67:89:AB"), Some([1, 0x23, 0x45, 0x67, 0x89, 0xAB]));
        assert!(super::parse_mac("x").is_none());
    }
}

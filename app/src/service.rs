//! Windows service: starts with the PC, before anyone signs in.

use std::{ffi::OsString, path::Path, sync::Arc, time::Duration};

use anyhow::{Context, Result, bail};
use windows_service::{
    define_windows_service,
    service::*,
    service_control_handler::{self, ServiceControlHandlerResult},
    service_dispatcher,
    service_manager::{ServiceManager, ServiceManagerAccess},
};

use crate::{node::Status, os};

const NAME: &str = "Nremote";

define_windows_service!(ffi_main, service_main);

pub fn run() -> Result<()> {
    service_dispatcher::start(NAME, ffi_main)?;
    Ok(())
}

fn service_main(_: Vec<OsString>) {
    if let Err(e) = serve() {
        os::log(&format!("service: {e:#}"));
    }
}

enum Event {
    Stop,
    Shutdown,
    Sleep(std::sync::mpsc::Sender<()>),
    Wake,
}

fn serve() -> Result<()> {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let h = service_control_handler::register(NAME, move |c| match c {
        ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
        ServiceControl::Stop => {
            let _ = tx.send(Event::Stop);
            ServiceControlHandlerResult::NoError
        }
        ServiceControl::Shutdown => {
            let _ = tx.send(Event::Shutdown);
            ServiceControlHandlerResult::NoError
        }
        ServiceControl::PowerEvent(PowerEventParam::Suspend) => {
            // Windows waits for this answer before it sleeps (about 2 s).
            let (done, wait) = std::sync::mpsc::channel();
            let _ = tx.send(Event::Sleep(done));
            let _ = wait.recv_timeout(Duration::from_millis(1700));
            ServiceControlHandlerResult::NoError
        }
        ServiceControl::PowerEvent(PowerEventParam::ResumeAutomatic | PowerEventParam::ResumeSuspend) => {
            let _ = tx.send(Event::Wake);
            ServiceControlHandlerResult::NoError
        }
        ServiceControl::PowerEvent(_) => ServiceControlHandlerResult::NoError,
        _ => ServiceControlHandlerResult::NotImplemented,
    })?;
    let status = |s, code| ServiceStatus {
        service_type: ServiceType::OWN_PROCESS,
        current_state: s,
        controls_accepted: ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN | ServiceControlAccept::POWER_EVENT,
        exit_code: ServiceExitCode::Win32(code),
        checkpoint: 0,
        wait_hint: Duration::from_secs(10),
        process_id: None,
    };
    h.set_service_status(status(ServiceState::Running, 0))?;
    let rt = tokio::runtime::Runtime::new()?;
    let r: Result<()> = rt.block_on(async {
        // At startup the network may not be there yet.
        let node = loop {
            match crate::start(os::data_dir(), crate::ipc::PORT, os::ENGINE_PORT).await {
                Ok(n) => break n,
                Err(e) => os::log(&format!("start: {e:#}")),
            }
            match tokio::time::timeout(Duration::from_secs(10), rx.recv()).await {
                Ok(Some(Event::Stop | Event::Shutdown) | None) => return Ok(()),
                _ => {}
            }
        };
        engine(node.clone());
        os::hide_engine_icon();
        tokio::spawn(crate::update::run(node.clone()));
        while let Some(e) = rx.recv().await {
            match e {
                Event::Stop => return Ok(()),
                Event::Shutdown => {
                    node.farewell(Status::Off).await;
                    return Ok(());
                }
                Event::Sleep(done) => {
                    node.farewell(Status::Sleep).await;
                    let _ = done.send(());
                }
                Event::Wake => node.woke_up(),
            }
        }
        Ok(())
    });
    // Not waiting for tasks that could hold the PC's shutdown.
    rt.shutdown_timeout(Duration::from_millis(300));
    h.set_service_status(status(ServiceState::Stopped, r.is_err() as u32))?;
    r
}

fn engine(node: Arc<crate::node::Node>) {
    std::thread::spawn(move || {
        let (password, done) = {
            let s = node.st.lock().unwrap();
            (s.password.clone(), s.engine)
        };
        if done == os::ENGINE_SETUP {
            return;
        }
        match os::set_up_engine(&password) {
            Ok(()) => {
                let mut s = node.st.lock().unwrap();
                s.engine = os::ENGINE_SETUP;
                let _ = s.save();
                os::log("engine ready");
            }
            Err(e) => os::log(&format!("engine: {e:#}")),
        }
    });
}

fn acl(path: &Path, extra: &[&str]) -> Result<()> {
    let p = path.to_string_lossy().to_string();
    // S-1-5-18 = SYSTEM, S-1-5-32-544 = Administrators, whatever the language.
    let mut a = vec![p.as_str(), "/inheritance:r", "/grant:r"];
    let inherit = path.is_dir();
    a.push(if inherit { "*S-1-5-18:(OI)(CI)F" } else { "*S-1-5-18:F" });
    a.push(if inherit { "*S-1-5-32-544:(OI)(CI)F" } else { "*S-1-5-32-544:F" });
    a.extend(extra);
    let o = os::quiet("icacls", &a)?;
    if !o.status.success() {
        bail!("icacls: {}", String::from_utf8_lossy(&o.stderr));
    }
    Ok(())
}

/// Run by the installer, as administrator. `user` may open the window.
pub fn install(user: &str) -> Result<()> {
    let dir = os::data_dir();
    std::fs::create_dir_all(&dir)?;
    acl(&dir, &[])?;
    crate::ui_key(&dir)?;
    // An update runs without a user: whoever could open the window still can.
    if user != "-" {
        acl(&dir.join(crate::ipc::TOKEN), &[&format!("{user}:R")])?;
    }

    let exe = std::env::current_exe()?;
    let m = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT | ServiceManagerAccess::CREATE_SERVICE)?;
    let info = ServiceInfo {
        name: NAME.into(),
        display_name: NAME.into(),
        service_type: ServiceType::OWN_PROCESS,
        start_type: ServiceStartType::AutoStart,
        error_control: ServiceErrorControl::Normal,
        executable_path: exe.clone(),
        launch_arguments: vec!["service".into()],
        dependencies: vec![],
        account_name: None,
        account_password: None,
    };
    let access = ServiceAccess::CHANGE_CONFIG | ServiceAccess::START;
    let s = match m.open_service(NAME, access) {
        Ok(s) => {
            s.change_config(&info)?;
            s
        }
        Err(_) => m.create_service(&info, access)?,
    };
    s.set_description("Legătura dintre PC-urile tale")?;
    // Comes back by itself if it ever fails.
    os::quiet("sc", &["failure", NAME, "reset=", "86400", "actions=", "restart/5000/restart/15000/restart/60000"])?;
    let exe = exe.to_string_lossy().to_string();
    let _ = os::quiet("netsh", &["advfirewall", "firewall", "delete", "rule", "name=Nremote"]);
    os::quiet("netsh", &["advfirewall", "firewall", "add", "rule", "name=Nremote", "dir=in", "action=allow", "protocol=UDP", &format!("program={exe}")])?;
    // Nobody reaches the desktop engine from the network, only through Nremote.
    os::quiet("netsh", &["advfirewall", "firewall", "add", "rule", "name=Nremote", "dir=in", "action=block", "protocol=TCP", "localport=21118"])?;
    os::log(&format!("wake-on-lan: {}", os::allow_wake()));
    s.start(&[] as &[&str]).context("service start")?;
    Ok(())
}

pub fn start() -> Result<()> {
    let m = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)?;
    m.open_service(NAME, ServiceAccess::START)?.start(&[] as &[&str])?;
    Ok(())
}

pub fn stop(delete: bool) -> Result<()> {
    let m = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)?;
    let Ok(s) = m.open_service(NAME, ServiceAccess::STOP | ServiceAccess::DELETE | ServiceAccess::QUERY_STATUS) else { return Ok(()) };
    let _ = s.stop();
    for _ in 0..40 {
        if s.query_status()?.current_state == ServiceState::Stopped {
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    if delete {
        s.delete()?;
        let _ = os::quiet("netsh", &["advfirewall", "firewall", "delete", "rule", "name=Nremote"]);
        let _ = os::quiet("netsh", &["advfirewall", "firewall", "delete", "rule", "name=Nremote engine"]);
    }
    Ok(())
}

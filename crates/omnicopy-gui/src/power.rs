use std::process::Command;

use omnicopy_core::model::OnFinish;

pub fn run(action: OnFinish) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        match action {
            OnFinish::KeepOpen | OnFinish::CloseApp => Ok(()),
            OnFinish::Shutdown => run_command("systemctl", &["poweroff"]),
            OnFinish::Sleep => run_command("systemctl", &["suspend"]),
            OnFinish::Hibernate => run_command("systemctl", &["hibernate"]),
        }
    }
    #[cfg(windows)]
    {
        match action {
            OnFinish::KeepOpen | OnFinish::CloseApp => Ok(()),
            OnFinish::Shutdown => run_command("shutdown", &["/s", "/t", "0"]),
            OnFinish::Sleep => run_command(
                "rundll32.exe",
                &["powrprof.dll,SetSuspendState", "0", "1", "0"],
            ),
            OnFinish::Hibernate => run_command("shutdown", &["/h"]),
        }
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = action;
        Err("the on-finish power action is not supported on this platform".to_string())
    }
}

pub fn run_async(action: OnFinish) -> std::sync::mpsc::Receiver<Result<(), String>> {
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = sender.send(run(action));
    });
    receiver
}

pub fn check_available(action: OnFinish) -> Result<(), String> {
    match action {
        OnFinish::KeepOpen | OnFinish::CloseApp => Ok(()),
        OnFinish::Shutdown => Ok(()),
        OnFinish::Sleep | OnFinish::Hibernate => {
            if cfg!(target_os = "linux") {
                Ok(())
            } else {
                Err("power actions are not implemented on this platform".to_string())
            }
        }
    }
}

fn run_command(name: &str, args: &[&str]) -> Result<(), String> {
    let status = Command::new(name)
        .args(args)
        .status()
        .map_err(|error| format!("{name} is not available: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{name} exited with {status}"))
    }
}

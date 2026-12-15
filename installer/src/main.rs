#![windows_subsystem = "windows"]

use std::os::windows::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use windows_sys::Win32::UI::WindowsAndMessaging::{
    IDYES, MB_ICONERROR, MB_ICONINFORMATION, MB_ICONQUESTION, MB_OK, MB_YESNO, MessageBoxW,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const DETACHED_PROCESS: u32 = 0x0000_0008;

const APP_NAME: &str = "RWhatsapp";
const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Embedded release payload (`RWhatsapp.exe`, `RWhatsapp-daemon.exe`, `RWhatsapp-cli.exe`, license).
const PAYLOAD_ZIP: &[u8] = include_bytes!("../payload.zip");

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let silent = args.iter().any(|a| a.eq_ignore_ascii_case("--silent"));
    let exe_name = std::env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()))
        .unwrap_or_default();
    let is_uninstall = args.iter().any(|a| a.eq_ignore_ascii_case("--uninstall"))
        || exe_name.contains("uninstall");

    let result = if is_uninstall {
        run_uninstall(silent)
    } else {
        run_install(silent)
    };

    if let Err(err) = result {
        if !silent {
            msg_box(
                &format!("{APP_NAME} Setup Error"),
                &err,
                MB_OK | MB_ICONERROR,
            );
        }
        std::process::exit(1);
    }
}

fn install_dir() -> Result<PathBuf, String> {
    let local_app_data = std::env::var_os("LOCALAPPDATA")
        .ok_or_else(|| "LOCALAPPDATA environment variable is not set".to_owned())?;
    Ok(PathBuf::from(local_app_data)
        .join("Programs")
        .join(APP_NAME))
}

fn data_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("oxidezap"))
}

fn run_install(silent: bool) -> Result<(), String> {
    let target_dir = install_dir()?;
    let current_exe =
        std::env::current_exe().map_err(|e| format!("Cannot locate installer path: {e}"))?;

    // Stop any running instances cleanly before replacing binaries.
    stop_running_processes();

    std::fs::create_dir_all(&target_dir)
        .map_err(|e| format!("Failed to create install folder {}: {e}", target_dir.display()))?;

    // Write embedded payload zip to temp and extract into install_dir.
    let stage_zip = std::env::temp_dir().join("rwhatsapp-setup-payload.zip");
    std::fs::write(&stage_zip, PAYLOAD_ZIP)
        .map_err(|e| format!("Failed to write temporary archive: {e}"))?;

    let ps_zip = stage_zip.to_string_lossy().replace('\'', "''");
    let ps_dest = target_dir.to_string_lossy().replace('\'', "''");
    run_ps(&format!(
        "$ErrorActionPreference='Stop'; \
         Expand-Archive -Force -Path '{ps_zip}' -DestinationPath '{ps_dest}'"
    ))?;
    let _ = std::fs::remove_file(&stage_zip);

    // Copy self as the uninstaller inside the install directory.
    let uninstaller_path = target_dir.join("Uninstall-RWhatsapp.exe");
    if current_exe != uninstaller_path {
        let _ = std::fs::copy(&current_exe, &uninstaller_path);
    }

    let app_exe = target_dir.join("RWhatsapp.exe");
    if !app_exe.is_file() {
        return Err(format!(
            "Installation archive did not contain {}",
            app_exe.display()
        ));
    }

    // Create Desktop & Start Menu shortcuts (via ASCII temp path + UTF-16 Copy-Item so
    // Hebrew/Unicode OneDrive Desktop paths like "שולחן העבודה" always work) and
    // register in Windows Installed Apps.
    let ps_app = app_exe.to_string_lossy().replace('\'', "''");
    let ps_uninst = uninstaller_path.to_string_lossy().replace('\'', "''");
    let ps_dir = target_dir.to_string_lossy().replace('\'', "''");
    run_ps(&format!(
        "$ErrorActionPreference='Stop'; \
         $ws = New-Object -ComObject WScript.Shell; \
         $tmpAppLnk = Join-Path $env:TEMP '{APP_NAME}.lnk'; \
         $s1 = $ws.CreateShortcut($tmpAppLnk); \
         $s1.TargetPath = '{ps_app}'; \
         $s1.WorkingDirectory = '{ps_dir}'; \
         $s1.Save(); \
         $tmpUninstLnk = Join-Path $env:TEMP 'Uninstall {APP_NAME}.lnk'; \
         $s3 = $ws.CreateShortcut($tmpUninstLnk); \
         $s3.TargetPath = '{ps_uninst}'; \
         $s3.Arguments = '--uninstall'; \
         $s3.WorkingDirectory = '{ps_dir}'; \
         $s3.Save(); \
         try {{ \
           $desktop = [Environment]::GetFolderPath('Desktop'); \
           if ($desktop -and (Test-Path -LiteralPath $desktop)) {{ \
             Copy-Item -Force -LiteralPath $tmpAppLnk -Destination (Join-Path $desktop '{APP_NAME}.lnk'); \
           }} \
         }} catch {{}} \
         try {{ \
           $startDir = Join-Path ([Environment]::GetFolderPath('Programs')) '{APP_NAME}'; \
           New-Item -ItemType Directory -Force -Path $startDir | Out-Null; \
           Copy-Item -Force -LiteralPath $tmpAppLnk -Destination (Join-Path $startDir '{APP_NAME}.lnk'); \
           Copy-Item -Force -LiteralPath $tmpUninstLnk -Destination (Join-Path $startDir 'Uninstall {APP_NAME}.lnk'); \
         }} catch {{}} \
         Remove-Item -Force -ErrorAction SilentlyContinue $tmpAppLnk, $tmpUninstLnk; \
         $reg = 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\{APP_NAME}'; \
         New-Item -Path $reg -Force | Out-Null; \
         Set-ItemProperty -Path $reg -Name 'DisplayName' -Value '{APP_NAME}'; \
         Set-ItemProperty -Path $reg -Name 'DisplayVersion' -Value '{APP_VERSION}'; \
         Set-ItemProperty -Path $reg -Name 'Publisher' -Value 'RWhatsapp'; \
         Set-ItemProperty -Path $reg -Name 'InstallLocation' -Value '{ps_dir}'; \
         Set-ItemProperty -Path $reg -Name 'DisplayIcon' -Value '{ps_app}'; \
         Set-ItemProperty -Path $reg -Name 'UninstallString' -Value '\"{ps_uninst}\" --uninstall'; \
         Set-ItemProperty -Path $reg -Name 'NoModify' -Value 1 -Type DWord; \
         Set-ItemProperty -Path $reg -Name 'NoRepair' -Value 1 -Type DWord"
    ))?;

    // Launch RWhatsapp immediately.
    Command::new(&app_exe)
        .current_dir(&target_dir)
        .creation_flags(DETACHED_PROCESS)
        .spawn()
        .map_err(|e| format!("Installed successfully, but failed to launch {APP_NAME}: {e}"))?;

    if !silent {
        msg_box(
            &format!("{APP_NAME} Installed"),
            &format!(
                "{APP_NAME} v{APP_VERSION} has been installed to:\n{}\n\nDesktop and Start Menu shortcuts were created.",
                target_dir.display()
            ),
            MB_OK | MB_ICONINFORMATION,
        );
    }

    Ok(())
}

fn run_uninstall(silent: bool) -> Result<(), String> {
    if !silent {
        let confirm = msg_box(
            &format!("Uninstall {APP_NAME}"),
            &format!(
                "Are you sure you want to completely remove {APP_NAME}, its shortcuts, and its local app data?"
            ),
            MB_YESNO | MB_ICONQUESTION,
        );
        if confirm != IDYES {
            return Ok(());
        }
    }

    stop_running_processes();

    // Remove Desktop shortcut, Start Menu folder, and Uninstall registry entry.
    let _ = run_ps(&format!(
        "$desktop = [Environment]::GetFolderPath('Desktop'); \
         Remove-Item -Force -ErrorAction SilentlyContinue (Join-Path $desktop '{APP_NAME}.lnk'); \
         $startDir = Join-Path ([Environment]::GetFolderPath('Programs')) '{APP_NAME}'; \
         Remove-Item -Recurse -Force -ErrorAction SilentlyContinue $startDir; \
         Remove-Item -Recurse -Force -ErrorAction SilentlyContinue 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\{APP_NAME}'"
    ));

    // Remove local app data/cache folder.
    if let Some(data) = data_dir() {
        let _ = std::fs::remove_dir_all(&data);
    }

    // Schedule removal of the install directory after this uninstaller exits.
    if let Ok(target_dir) = install_dir() {
        schedule_self_delete(&target_dir);
    }

    if !silent {
        msg_box(
            &format!("{APP_NAME} Uninstalled"),
            &format!("{APP_NAME} has been completely removed from your computer."),
            MB_OK | MB_ICONINFORMATION,
        );
    }

    Ok(())
}

fn stop_running_processes() {
    for proc_name in [
        "RWhatsapp.exe",
        "RWhatsapp-daemon.exe",
        "oxidezap.exe",
        "oxidezapd.exe",
    ] {
        let _ = Command::new("taskkill")
            .args(["/IM", proc_name, "/F"])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
    }
    std::thread::sleep(std::time::Duration::from_millis(600));
}

fn schedule_self_delete(dir: &Path) {
    let dir_str = dir.to_string_lossy();
    let cmd = format!("ping 127.0.0.1 -n 3 >NUL & rmdir /S /Q \"{dir_str}\"");
    let _ = Command::new("cmd.exe")
        .args(["/C", &cmd])
        .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS)
        .spawn();
}

fn run_ps(script: &str) -> Result<(), String> {
    let output = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Failed to run PowerShell helper: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let brief = stderr.lines().next().unwrap_or("PowerShell error").trim();
        return Err(brief.to_owned());
    }
    Ok(())
}

fn msg_box(title: &str, text: &str, flags: u32) -> i32 {
    let title_w: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    let text_w: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe { MessageBoxW(std::ptr::null_mut(), text_w.as_ptr(), title_w.as_ptr(), flags) }
}

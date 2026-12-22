#![windows_subsystem = "windows"]

use std::io::{Cursor, Read};
use std::os::windows::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use windows::Win32::Foundation::{CloseHandle, MAX_PATH};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize, IPersistFile,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Programs, IShellLinkW, SHGetKnownFolderPath, ShellLink,
};
use windows::Win32::UI::WindowsAndMessaging::{
    IDYES, MB_ICONERROR, MB_ICONINFORMATION, MB_ICONQUESTION, MB_OK, MB_YESNO, MESSAGEBOX_STYLE,
    MessageBoxW,
};
use windows::core::{HSTRING, Interface, PCWSTR};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const DETACHED_PROCESS: u32 = 0x0000_0008;

const APP_NAME: &str = "RWhatsapp";
const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
const UNINSTALL_REG_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\RWhatsapp";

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
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("RWhatsapp"))
}

fn run_install(silent: bool) -> Result<(), String> {
    let target_dir = install_dir()?;
    let current_exe =
        std::env::current_exe().map_err(|e| format!("Cannot locate installer path: {e}"))?;

    // When launched by the in-app updater (`--silent`), give the parent RWhatsapp.exe
    // a moment to exit cleanly before stopping any remaining processes.
    if silent {
        std::thread::sleep(std::time::Duration::from_millis(800));
    }
    // Stop any running instances natively via Win32 ToolHelp + TerminateProcess.
    stop_running_processes();

    std::fs::create_dir_all(&target_dir).map_err(|e| {
        format!(
            "Failed to create install folder {}: {e}",
            target_dir.display()
        )
    })?;

    // Extract embedded zip archive directly from memory (zero temp zip, zero PowerShell).
    extract_embedded_zip(&target_dir)?;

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

    // Create Desktop & Start Menu shortcuts natively via Win32 COM IShellLinkW (full UTF-16).
    let _ = create_shortcuts(&app_exe, &uninstaller_path, &target_dir);

    // Register in Windows Installed Apps natively via Win32 Registry API.
    let _ = register_uninstaller(&app_exe, &uninstaller_path, &target_dir);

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

    // Remove Desktop shortcut and Start Menu folder natively.
    if let Some(desktop) = known_folder(&FOLDERID_Desktop) {
        let _ = std::fs::remove_file(desktop.join(format!("{APP_NAME}.lnk")));
    }
    if let Some(programs) = known_folder(&FOLDERID_Programs) {
        let _ = std::fs::remove_dir_all(programs.join(APP_NAME));
    }

    // Remove Uninstall registry key natively.
    let _ = windows_registry::CURRENT_USER.remove_tree(UNINSTALL_REG_SUBKEY);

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

fn extract_embedded_zip(dest: &Path) -> Result<(), String> {
    let reader = Cursor::new(PAYLOAD_ZIP);
    let mut archive =
        zip::ZipArchive::new(reader).map_err(|e| format!("Invalid embedded archive: {e}"))?;
    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("Failed reading archive entry {i}: {e}"))?;
        let Some(enclosed) = entry.enclosed_name() else {
            continue;
        };
        let out_path = dest.join(&enclosed);
        if entry.is_dir() {
            std::fs::create_dir_all(&out_path)
                .map_err(|e| format!("Failed creating {}: {e}", out_path.display()))?;
        } else {
            if let Some(parent) = out_path.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("Failed creating {}: {e}", parent.display()))?;
            }
            let mut buf = Vec::with_capacity(entry.size() as usize);
            entry
                .read_to_end(&mut buf)
                .map_err(|e| format!("Failed reading {}: {e}", enclosed.display()))?;
            write_with_retry(&out_path, &buf)?;
        }
    }
    Ok(())
}

fn write_with_retry(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut last_err = None;
    for attempt in 0..8 {
        match std::fs::write(path, bytes) {
            Ok(()) => return Ok(()),
            Err(e) => {
                last_err = Some(e);
                if attempt < 7 {
                    std::thread::sleep(std::time::Duration::from_millis(350));
                }
            }
        }
    }
    Err(format!(
        "Failed writing {}: {}",
        path.display(),
        last_err.unwrap()
    ))
}

fn register_uninstaller(
    app_exe: &Path,
    uninstaller_path: &Path,
    install_dir: &Path,
) -> Result<(), String> {
    let key = windows_registry::CURRENT_USER
        .create(UNINSTALL_REG_SUBKEY)
        .map_err(|e| format!("Registry error: {e}"))?;
    let _ = key.set_string("DisplayName", APP_NAME);
    let _ = key.set_string("DisplayVersion", APP_VERSION);
    let _ = key.set_string("Publisher", APP_NAME);
    let _ = key.set_string("InstallLocation", &install_dir.to_string_lossy());
    let _ = key.set_string("DisplayIcon", &app_exe.to_string_lossy());
    let _ = key.set_string(
        "UninstallString",
        &format!("\"{}\" --uninstall", uninstaller_path.to_string_lossy()),
    );
    let _ = key.set_u32("NoModify", 1);
    let _ = key.set_u32("NoRepair", 1);
    Ok(())
}

fn create_shortcuts(
    app_exe: &Path,
    uninstaller_path: &Path,
    working_dir: &Path,
) -> Result<(), String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    if let Some(desktop) = known_folder(&FOLDERID_Desktop) {
        let _ = create_lnk(&desktop.join(format!("{APP_NAME}.lnk")), app_exe, "", working_dir);
    }
    if let Some(programs) = known_folder(&FOLDERID_Programs) {
        // Remove legacy top-level Start Menu shortcut that pointed to a missing RWhatsapp.ico.
        let legacy_lnk = programs.join(format!("{APP_NAME}.lnk"));
        if legacy_lnk.is_file() {
            let _ = std::fs::remove_file(&legacy_lnk);
        }
        let start_dir = programs.join(APP_NAME);
        if std::fs::create_dir_all(&start_dir).is_ok() {
            let _ = create_lnk(
                &start_dir.join(format!("{APP_NAME}.lnk")),
                app_exe,
                "",
                working_dir,
            );
            let _ = create_lnk(
                &start_dir.join(format!("Uninstall {APP_NAME}.lnk")),
                uninstaller_path,
                "--uninstall",
                working_dir,
            );
        }
    }
    unsafe {
        CoUninitialize();
    }
    Ok(())
}

fn create_lnk(lnk_path: &Path, target: &Path, args: &str, work_dir: &Path) -> Result<(), String> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| format!("CoCreateInstance failed: {e}"))?;
        link.SetPath(&HSTRING::from(target.as_os_str()))
            .map_err(|e| format!("SetPath failed: {e}"))?;
        if !args.is_empty() {
            link.SetArguments(&HSTRING::from(args))
                .map_err(|e| format!("SetArguments failed: {e}"))?;
        }
        link.SetWorkingDirectory(&HSTRING::from(work_dir.as_os_str()))
            .map_err(|e| format!("SetWorkingDirectory failed: {e}"))?;
        let _ = link.SetIconLocation(&HSTRING::from(target.as_os_str()), 0);
        let persist: IPersistFile = link
            .cast()
            .map_err(|e| format!("IPersistFile cast failed: {e}"))?;
        let path_h = HSTRING::from(lnk_path.as_os_str());
        persist
            .Save(PCWSTR(path_h.as_ptr()), true)
            .map_err(|e| format!("Save shortcut failed: {e}"))?;
    }
    Ok(())
}

fn known_folder(id: &windows::core::GUID) -> Option<PathBuf> {
    unsafe {
        let raw = SHGetKnownFolderPath(id, windows::Win32::UI::Shell::KF_FLAG_DEFAULT, None).ok()?;
        let s = raw.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(raw.0 as *const _));
        s.map(PathBuf::from)
    }
}

fn stop_running_processes() {
    let my_pid = std::process::id();
    let targets = [
        "rwhatsapp.exe",
        "rwhatsapp-daemon.exe",
    ];
    let mut terminated_any = false;
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                if entry.th32ProcessID != my_pid {
                    let len = entry
                        .szExeFile
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(MAX_PATH as usize);
                    let name = String::from_utf16_lossy(&entry.szExeFile[..len]).to_lowercase();
                    if targets.iter().any(|t| *t == name)
                        && let Ok(handle) =
                            OpenProcess(PROCESS_TERMINATE, false, entry.th32ProcessID)
                    {
                        let _ = TerminateProcess(handle, 0);
                        let _ = CloseHandle(handle);
                        terminated_any = true;
                    }
                }
                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
    }
    if terminated_any {
        std::thread::sleep(std::time::Duration::from_millis(600));
    }
}

fn schedule_self_delete(dir: &Path) {
    let dir_str = dir.to_string_lossy();
    let cmd = format!("ping 127.0.0.1 -n 3 >NUL & rmdir /S /Q \"{dir_str}\"");
    let _ = Command::new("cmd.exe")
        .args(["/C", &cmd])
        .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS)
        .spawn();
}

fn msg_box(title: &str, text: &str, flags: MESSAGEBOX_STYLE) -> windows::Win32::UI::WindowsAndMessaging::MESSAGEBOX_RESULT {
    let title_h = HSTRING::from(title);
    let text_h = HSTRING::from(text);
    unsafe { MessageBoxW(None, PCWSTR(text_h.as_ptr()), PCWSTR(title_h.as_ptr()), flags) }
}

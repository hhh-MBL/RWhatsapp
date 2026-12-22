//! Lightweight GitHub Releases self-updater for desktop builds.
//!
//! Checks `https://api.github.com/repos/<owner>/<repo>/releases/latest`, compares
//! semantic versions against `CARGO_PKG_VERSION`, and on Windows downloads the
//! release `.zip`, stages a tiny detached `.cmd` swapper, and relaunches the app.
//!
//! The target repository defaults to `alibaba158/rwhatsapp-whatsapp`, and can be
//! overridden at build time via `RWHATSAPP_UPDATE_REPO` or at runtime by placing
//! an `update-repo.txt` file containing `owner/repo` beside `RWhatsapp.exe`.

use serde::Deserialize;

/// Default GitHub `owner/repo` checked for new releases.
pub const DEFAULT_UPDATE_REPO: &str = match option_env!("RWHATSAPP_UPDATE_REPO") {
    Some(repo) => repo,
    None => "hhh-MBL/RWhatsapp",
};

/// Current application version.
pub const fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// UI-facing state for the nav-rail update button.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum UpdateState {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available {
        version: String,
        download_url: String,
    },
    Downloading {
        version: String,
        progress_pct: u8,
    },
    Error(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub version: String,
    pub download_url: String,
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[derive(Debug, Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
}

/// Resolve the GitHub `owner/repo` to check, honoring an optional `update-repo.txt`
/// next to the executable so any installed copy can be retargeted without rebuilding.
pub fn configured_repo() -> String {
    #[cfg(not(target_family = "wasm"))]
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
        && let Ok(raw) = std::fs::read_to_string(dir.join("update-repo.txt"))
    {
        let trimmed = raw.trim();
        if !trimmed.is_empty() && trimmed.contains('/') {
            return trimmed.to_owned();
        }
    }
    DEFAULT_UPDATE_REPO.to_owned()
}

/// Parse a `v1.2.3` or `1.2.3-beta` tag into `(major, minor, patch)`.
pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let clean = raw.trim().trim_start_matches(['v', 'V']);
    let core = clean.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

/// Returns `true` when `candidate` is strictly newer than `current`.
pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    match (parse_semver(current), parse_semver(candidate)) {
        (Some(cur), Some(cand)) => cand > cur,
        _ => false,
    }
}

/// Pick the best Windows archive (`.zip`) or installer (`.exe`) asset from a GitHub release.
/// Prefers plain `.zip` archives for in-app updates so Windows/AV never scans a
/// newly downloaded self-extracting `.exe` dropper on every update.
fn select_windows_asset_url(assets: &[GithubAsset]) -> Option<String> {
    assets
        .iter()
        .find(|a| {
            let n = a.name.to_ascii_lowercase();
            n.ends_with(".zip") && (n.contains("windows") || n.contains("win"))
        })
        .or_else(|| {
            assets
                .iter()
                .find(|a| a.name.to_ascii_lowercase().ends_with(".zip"))
        })
        .or_else(|| {
            assets.iter().find(|a| {
                let n = a.name.to_ascii_lowercase();
                n.ends_with(".exe") && (n.contains("setup") || n.contains("rwhatsapp"))
            })
        })
        .map(|a| a.browser_download_url.clone())
}

/// Query GitHub Releases for the latest version of `repo` using the lightweight
/// `/releases/latest` redirect (avoids GitHub's 60 req/hr unauthenticated API limit
/// so 10-second polling works reliably on every device).
#[cfg(target_os = "windows")]
pub fn check_latest_release(repo: &str) -> Result<Option<ReleaseInfo>, String> {
    use std::os::windows::process::CommandExt as _;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let url = format!("https://github.com/{repo}/releases/latest");
    let output = std::process::Command::new("curl.exe")
        .args([
            "-sI",
            "--ssl-no-revoke",
            "--max-time",
            "5",
            "-A",
            "rwhatsapp-updater",
            &url,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("failed to launch update check: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let brief = stderr.lines().next().unwrap_or("request failed").trim();
        return Err(brief.to_owned());
    }

    let headers = String::from_utf8_lossy(&output.stdout);
    let location = headers
        .lines()
        .find_map(|line| {
            let (name, val) = line.split_once(':')?;
            name.trim()
                .eq_ignore_ascii_case("location")
                .then(|| val.trim().to_owned())
        })
        .unwrap_or_default();
    let tag = location
        .rsplit("/releases/tag/")
        .next()
        .filter(|t| !t.is_empty() && *t != location)
        .map(|t| t.split(['?', '#']).next().unwrap_or(t).trim().to_owned());

    let Some(tag_name) = tag else {
        return Ok(None);
    };

    if !is_newer_version(current_version(), &tag_name) {
        return Ok(None);
    }

    let zip_url =
        format!("https://github.com/{repo}/releases/download/{tag_name}/RWhatsapp-windows.zip");
    let zip_ok = std::process::Command::new("curl.exe")
        .args([
            "-sfI",
            "--ssl-no-revoke",
            "--max-time",
            "5",
            "-A",
            "rwhatsapp-updater",
            &zip_url,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .is_ok_and(|o| o.status.success());
    let download_url = if zip_ok {
        zip_url
    } else {
        format!("https://github.com/{repo}/releases/download/{tag_name}/RWhatsapp-Setup.exe")
    };

    Ok(Some(ReleaseInfo {
        version: tag_name,
        download_url,
    }))
}

#[cfg(not(target_os = "windows"))]
pub fn check_latest_release(_repo: &str) -> Result<Option<ReleaseInfo>, String> {
    Err("in-app self-update is currently supported on Windows".to_owned())
}

/// Download the release zip, extract it, and spawn a detached `.cmd` script that
/// waits for `RWhatsapp.exe` to exit, replaces the binaries, and relaunches the app.
#[cfg(target_os = "windows")]
pub fn download_and_stage_update(
    download_url: &str,
    version: &str,
    progress: std::sync::Arc<std::sync::atomic::AtomicU8>,
) -> Result<(), String> {
    use std::os::windows::process::CommandExt as _;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const DETACHED_PROCESS: u32 = 0x0000_0008;

    let exe_path =
        std::env::current_exe().map_err(|e| format!("cannot locate current executable: {e}"))?;
    let install_dir = exe_path
        .parent()
        .ok_or_else(|| "cannot locate install directory".to_owned())?;

    let stage_root = std::env::var_os("LOCALAPPDATA")
        .map(|d| std::path::PathBuf::from(d).join("RWhatsapp").join("updates"))
        .unwrap_or_else(|| std::env::temp_dir().join("rwhatsapp-update"));
    let _ = std::fs::remove_dir_all(&stage_root);
    std::fs::create_dir_all(&stage_root)
        .map_err(|e| format!("cannot create staging directory: {e}"))?;

    // Helper: download with Windows built-in `curl.exe` (`--ssl-no-revoke` avoids Avast/AV
    // revocation check failures and reports live progress percentages).
    let curl_download = |url: &str, out_path: &std::path::Path| -> Result<(), String> {
        use std::io::Read as _;
        use std::sync::atomic::Ordering;
        let mut child = std::process::Command::new("curl.exe")
            .args([
                "-fL",
                "--ssl-no-revoke",
                "--retry",
                "2",
                "-#",
                "-A",
                "rwhatsapp-updater",
                "-o",
                &out_path.to_string_lossy(),
                url,
            ])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("failed to download {version}: {e}"))?;

        let mut stderr_tail = String::new();
        if let Some(mut stderr) = child.stderr.take() {
            let mut buf = [0u8; 256];
            let mut chunk = String::new();
            while let Ok(n) = stderr.read(&mut buf) {
                if n == 0 {
                    break;
                }
                let s = String::from_utf8_lossy(&buf[..n]);
                chunk.push_str(&s);
                if chunk.len() > 512 {
                    let drain = chunk.len() - 256;
                    chunk.drain(..drain);
                }
                for part in chunk.split(['\r', '\n']) {
                    if let Some(pct_idx) = part.rfind('%') {
                        let before = &part[..pct_idx];
                        if let Some(num_str) = before.split_whitespace().last() {
                            if let Ok(val) = num_str.parse::<f32>() {
                                let clamped = val.clamp(0.0, 100.0).round() as u8;
                                progress.store(clamped, Ordering::Relaxed);
                            }
                        }
                    }
                }
                stderr_tail = chunk.clone();
            }
        }
        let status = child
            .wait()
            .map_err(|e| format!("failed waiting for download {version}: {e}"))?;
        if !status.success() {
            let brief = stderr_tail
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("download failed")
                .trim();
            return Err(brief.to_owned());
        }
        progress.store(100, Ordering::Relaxed);
        let meta = std::fs::metadata(out_path)
            .map_err(|e| format!("downloaded update file missing: {e}"))?;
        if meta.len() < 1_000_000 {
            return Err(format!(
                "downloaded update is too small ({} bytes)",
                meta.len()
            ));
        }
        Ok(())
    };

    // Fallback for older releases that only published `RWhatsapp-Setup.exe`.
    if download_url.to_ascii_lowercase().ends_with(".exe") {
        let setup_path = stage_root.join("RWhatsapp-Setup.exe");
        curl_download(download_url, &setup_path)?;
        std::process::Command::new(&setup_path)
            .arg("--silent")
            .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS)
            .spawn()
            .map_err(|e| format!("cannot launch installer: {e}"))?;
        return Ok(());
    }

    // Preferred path: download plain `RWhatsapp-windows.zip`, extract via built-in `tar.exe`,
    // swap files in place by renaming running executables to `.old` (no self-extracting `.exe`,
    // no `.cmd` script, no PowerShell), and relaunch the new `RWhatsapp.exe --after-update`.
    let zip_path = stage_root.join("RWhatsapp-windows.zip");
    let extract_dir = stage_root.join("extracted");
    std::fs::create_dir_all(&extract_dir)
        .map_err(|e| format!("cannot create extract directory: {e}"))?;

    curl_download(download_url, &zip_path)?;

    let tar_status = std::process::Command::new("tar.exe")
        .args([
            "-xf",
            &zip_path.to_string_lossy(),
            "-C",
            &extract_dir.to_string_lossy(),
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| format!("failed to extract update archive: {e}"))?;
    if !tar_status.success() {
        return Err("failed to extract update archive".to_owned());
    }

    // Locate the folder containing the extracted `RWhatsapp.exe`.
    let payload_dir = find_payload_dir(&extract_dir)
        .ok_or_else(|| "downloaded archive does not contain RWhatsapp.exe".to_owned())?;

    let mut swapped: Vec<(std::path::PathBuf, std::path::PathBuf)> = Vec::new();
    let entries = std::fs::read_dir(&payload_dir)
        .map_err(|e| format!("cannot read extracted update folder: {e}"))?;
    for entry in entries.flatten() {
        let src = entry.path();
        if !src.is_file() {
            continue;
        }
        let Some(name) = src.file_name() else {
            continue;
        };
        let dest = install_dir.join(name);
        let backup = install_dir.join(format!("{}.old", name.to_string_lossy()));
        let _ = std::fs::remove_file(&backup);
        let had_existing = dest.exists();
        if had_existing {
            if let Err(e) = std::fs::rename(&dest, &backup) {
                for (orig, old) in swapped.into_iter().rev() {
                    let _ = std::fs::remove_file(&orig);
                    let _ = std::fs::rename(&old, &orig);
                }
                return Err(format!("cannot replace {}: {e}", name.to_string_lossy()));
            }
        }
        if let Err(e) = std::fs::copy(&src, &dest) {
            if had_existing {
                let _ = std::fs::rename(&backup, &dest);
            }
            for (orig, old) in swapped.into_iter().rev() {
                let _ = std::fs::remove_file(&orig);
                let _ = std::fs::rename(&old, &orig);
            }
            return Err(format!("cannot copy {}: {e}", name.to_string_lossy()));
        }
        if had_existing {
            swapped.push((dest, backup));
        }
    }

    let _ = std::fs::remove_dir_all(&stage_root);

    std::process::Command::new(install_dir.join("RWhatsapp.exe"))
        .arg("--after-update")
        .current_dir(install_dir)
        .creation_flags(DETACHED_PROCESS)
        .spawn()
        .map_err(|e| format!("cannot relaunch updated RWhatsapp.exe: {e}"))?;

    Ok(())
}

#[cfg(not(target_os = "windows"))]
pub fn download_and_stage_update(_download_url: &str, _version: &str) -> Result<(), String> {
    Err("in-app self-update is currently supported on Windows".to_owned())
}

#[cfg(target_os = "windows")]
fn find_payload_dir(root: &std::path::Path) -> Option<std::path::PathBuf> {
    let has_app = |dir: &std::path::Path| dir.join("RWhatsapp.exe").is_file();
    if has_app(root) {
        return Some(root.to_path_buf());
    }
    let entries = std::fs::read_dir(root).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() && has_app(&path) {
            return Some(path);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_parsing_and_comparison() {
        assert_eq!(parse_semver("v0.2.0"), Some((0, 2, 0)));
        assert_eq!(parse_semver("1.4.2-beta.1"), Some((1, 4, 2)));
        assert_eq!(parse_semver("2.0"), Some((2, 0, 0)));
        assert_eq!(parse_semver("invalid"), None);

        assert!(is_newer_version("0.1.0", "v0.1.1"));
        assert!(is_newer_version("0.1.0", "v0.2.0"));
        assert!(is_newer_version("0.9.9", "1.0.0"));
        assert!(!is_newer_version("0.2.0", "v0.2.0"));
        assert!(!is_newer_version("0.2.0", "v0.1.9"));
    }

    #[test]
    fn prefers_windows_zip_asset() {
        let assets = vec![
            GithubAsset {
                name: "rwhatsapp-linux-x86_64.tar.gz".into(),
                browser_download_url: "https://example.com/linux.tar.gz".into(),
            },
            GithubAsset {
                name: "rwhatsapp-windows-x86_64.zip".into(),
                browser_download_url: "https://example.com/win.zip".into(),
            },
        ];
        assert_eq!(
            select_windows_asset_url(&assets).as_deref(),
            Some("https://example.com/win.zip")
        );
    }
}

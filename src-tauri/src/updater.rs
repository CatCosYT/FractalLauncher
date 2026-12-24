use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use reqwest::Client;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

use crate::config::{github_repo, AppState};
use crate::l10n;
use crate::utils::{download_file_with_progress, AppError};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUpdateInfo {
    pub available: bool,
    pub critical: bool,
    pub current_version: String,
    pub latest_version: String,
    pub tag_name: String,
    pub release_name: String,
    pub body: String,
    pub published_at: String,
    pub html_url: String,
    pub download_url: Option<String>,
    pub asset_name: Option<String>,
    pub asset_size: Option<u64>,
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    name: Option<String>,
    body: Option<String>,
    draft: bool,
    prerelease: bool,
    published_at: Option<String>,
    html_url: String,
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    size: u64,
    browser_download_url: String,
}

/// "v0.5.4-alpha.2+build" -> ([0, 5, 4], Some("alpha.2"))
fn parse_semver(raw: &str) -> (Vec<u64>, Option<String>) {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let trimmed = trimmed.split('+').next().unwrap_or(trimmed);
    let (core, pre) = match trimmed.split_once('-') {
        Some((c, p)) => (c, Some(p.to_lowercase())),
        None => (trimmed, None),
    };
    let nums = core.split('.').map(|s| s.parse::<u64>().unwrap_or(0)).collect();
    (nums, pre)
}

/// Semver-порядок пререлизов: alpha < alpha.2 < alpha.10 < beta < rc.1
fn cmp_prerelease(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let mut ai = a.split('.');
    let mut bi = b.split('.');
    loop {
        match (ai.next(), bi.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) => {
                let ord = match (x.parse::<u64>(), y.parse::<u64>()) {
                    (Ok(nx), Ok(ny)) => nx.cmp(&ny),
                    (Ok(_), Err(_)) => Ordering::Less,
                    (Err(_), Ok(_)) => Ordering::Greater,
                    (Err(_), Err(_)) => x.cmp(y),
                };
                if ord != Ordering::Equal {
                    return ord;
                }
            }
        }
    }
}

fn is_newer_version(latest: &str, current: &str) -> bool {
    let (l_nums, l_pre) = parse_semver(latest);
    let (c_nums, c_pre) = parse_semver(current);
    let len = l_nums.len().max(c_nums.len());
    for i in 0..len {
        let a = l_nums.get(i).copied().unwrap_or(0);
        let b = c_nums.get(i).copied().unwrap_or(0);
        if a != b {
            return a > b;
        }
    }
    match (c_pre, l_pre) {
        (Some(_), None) => true,
        (None, Some(_)) => false,
        (Some(cp), Some(lp)) => cmp_prerelease(&lp, &cp) == std::cmp::Ordering::Greater,
        (None, None) => false,
    }
}

fn release_is_critical(rel: &GhRelease) -> bool {
    let hay = format!(
        "{} {} {}",
        rel.tag_name,
        rel.name.as_deref().unwrap_or(""),
        rel.body.as_deref().unwrap_or("")
    )
    .to_lowercase();
    [
        "[critical]",
        "[security]",
        "[important]",
        "importance: critical",
        "importance: security",
        "fractal-update: critical",
    ]
    .iter()
    .any(|m| hay.contains(m))
}

pub async fn check_github_update(
    http: &Client,
    current_version: &str,
    include_prerelease: bool,
) -> Result<AppUpdateInfo, String> {
    let repo = github_repo();
    let url = format!("https://api.github.com/repos/{repo}/releases?per_page=30");

    let releases: Vec<GhRelease> = http
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", "FractalLauncher-Updater")
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| l10n::f("up.github.connect", &[("e", e.to_string())]))?
        .error_for_status()
        .map_err(|e| l10n::f("up.github.status", &[("repo", repo.clone()), ("e", e.to_string())]))?
        .json()
        .await
        .map_err(|e| l10n::f("up.github.parse", &[("e", e.to_string())]))?;

    let Some(rel) = releases
        .into_iter()
        .filter(|r| !r.draft && (include_prerelease || !r.prerelease))
        .find(|r| is_newer_version(&r.tag_name, current_version))
    else {
        return Ok(AppUpdateInfo {
            available: false,
            critical: false,
            current_version: current_version.to_string(),
            latest_version: current_version.trim().trim_start_matches(['v', 'V']).to_string(),
            tag_name: String::new(),
            release_name: String::new(),
            body: String::new(),
            published_at: String::new(),
            html_url: format!("https://github.com/{repo}/releases"),
            download_url: None,
            asset_name: None,
            asset_size: None,
        });
    };

    // Приоритет: *-setup.exe → *setup*/*install*.exe → .msi → любой .exe.
    let names: Vec<String> = rel.assets.iter().map(|a| a.name.to_ascii_lowercase()).collect();
    let find = |f: &dyn Fn(&str) -> bool| names.iter().position(|n| f(n));
    let asset_idx = if cfg!(windows) {
        find(&|n| n.ends_with("-setup.exe"))
            .or_else(|| find(&|n| n.ends_with(".exe") && (n.contains("setup") || n.contains("install"))))
            .or_else(|| find(&|n| n.ends_with(".msi")))
            .or_else(|| find(&|n| n.ends_with(".exe")))
    } else {
        None
    };
    let setup_asset = asset_idx.map(|i| &rel.assets[i]);
    let critical = release_is_critical(&rel);
    let latest_clean = rel.tag_name.trim().trim_start_matches(['v', 'V']).to_string();

    Ok(AppUpdateInfo {
        available: true,
        critical,
        current_version: current_version.to_string(),
        latest_version: latest_clean,
        tag_name: rel.tag_name,
        release_name: rel.name.unwrap_or_default(),
        body: rel.body.unwrap_or_default(),
        published_at: rel.published_at.unwrap_or_default(),
        html_url: rel.html_url,
        download_url: setup_asset.map(|a| a.browser_download_url.clone()),
        asset_name: setup_asset.map(|a| a.name.clone()),
        asset_size: setup_asset.map(|a| a.size),
    })
}

pub async fn download_and_run_installer(
    app: &AppHandle,
    state: &AppState,
    task_id: Option<&str>,
    download_url: &str,
    asset_name: &str,
    expected_size: Option<u64>,
) -> Result<(), String> {
    if !cfg!(windows) {
        return Err(l10n::t("up.win.only"));
    }

    let safe_file = PathBuf::from(asset_name)
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| s.to_ascii_lowercase().ends_with(".exe"))
        .unwrap_or("FractalLauncher-Update-Setup.exe")
        .to_string();
    let dest = std::env::temp_dir().join(&safe_file);

    let cancel = state.cancels.register(task_id);
    let app_c = app.clone();
    let tid_c = task_id.map(str::to_string);

    let res = download_file_with_progress(
        &state.http,
        download_url,
        &dest,
        "",
        &cancel,
        |downloaded, total| {
            let tot = total.or(expected_size);
            let dl_mb = downloaded as f64 / (1024.0 * 1024.0);
            let msg = match tot {
                Some(t) if t > 0 => l10n::f(
                    "up.download.pair",
                    &[
                        ("dl", format!("{dl_mb:.1}")),
                        ("total", format!("{:.1}", t as f64 / (1024.0 * 1024.0))),
                    ],
                ),
                _ => l10n::f("up.download.single", &[("dl", format!("{dl_mb:.1}"))]),
            };
            let _ = app_c.emit(
                "app:updateProgress",
                serde_json::json!({
                    "taskId": tid_c, "stage": "downloading", "message": msg,
                    "completed": downloaded, "total": tot,
                }),
            );
        },
    )
    .await;
    state.cancels.remove(task_id);
    res.map_err(|e: AppError| e.to_string())?;

    let _ = app.emit(
        "app:updateProgress",
        serde_json::json!({ "taskId": task_id, "stage": "verify", "message": l10n::t("up.verify") }),
    );

    // Не запускаем мусор: размер должен совпасть с ассетом GitHub, файл обязан быть PE.
    let meta = tokio::fs::metadata(&dest).await.map_err(|e| e.to_string())?;
    if let Some(exp) = expected_size.filter(|s| *s > 0) {
        if meta.len() != exp {
            let _ = tokio::fs::remove_file(&dest).await;
            return Err(l10n::f(
                "up.sizeMismatch",
                &[("a", meta.len().to_string()), ("b", exp.to_string())],
            ));
        }
    }
    let mz_ok = {
        use std::io::Read;
        let mut head = [0u8; 2];
        std::fs::File::open(&dest)
            .and_then(|mut f| f.read_exact(&mut head))
            .is_ok()
            && &head == b"MZ"
    };
    if !mz_ok {
        let _ = tokio::fs::remove_file(&dest).await;
        return Err(l10n::t("up.notExe"));
    }

    let _ = app.emit(
        "app:updateProgress",
        serde_json::json!({ "taskId": task_id, "stage": "launching", "message": l10n::t("up.launching") }),
    );

    let current_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_string_lossy().into_owned()))
        .unwrap_or_default();

    let mut cmd = Command::new(&dest);
    cmd.arg("--auto-update");
    if !current_dir.is_empty() {
        cmd.arg("--dir").arg(&current_dir);
    }
    cmd.spawn()
        .map_err(|e| l10n::f("up.spawnFailed", &[("e", e.to_string())]))?;

    app.exit(0);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::is_newer_version;

    #[test]
    fn semver_order() {
        assert!(!is_newer_version("v0.5.4", "0.6.2"));
        assert!(is_newer_version("v0.6.2", "0.6.2-alpha"));
        assert!(is_newer_version("v0.6.2-alpha.2", "0.6.2-alpha"));
        assert!(is_newer_version("0.6.2-alpha.10", "0.6.2-alpha.2"));
        assert!(is_newer_version("0.6.2-beta", "0.6.2-alpha.9"));
        assert!(!is_newer_version("v0.6.2-alpha", "0.6.2"));
        assert!(!is_newer_version("v0.6.2", "0.6.2"));
    }
}
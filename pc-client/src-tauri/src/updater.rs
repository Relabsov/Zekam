// updater.rs — Self-updating 1-click auto-updater for Zekam PC (via https://zekam.relabsov.ru/version.json).

use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use std::env;
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;
#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

pub const LOCAL_PC_BUILD: u32 = 7;
const MANIFEST_URLS: &[&str] = &[
    "https://zekam.relabsov.ru/version.json",
    "https://zekam.pages.dev/version.json",
];

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RemoteManifest {
    pc_build: u32,
    #[serde(default)]
    notes: String,
    pc_exe_url: String,
    #[serde(default)]
    plugin_url: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckResult {
    pub available: bool,
    pub local_build: u32,
    pub remote_build: u32,
    pub notes: String,
    pub pc_exe_url: String,
    pub plugin_url: Option<String>,
}

#[tauri::command]
pub async fn check_pc_update() -> Result<UpdateCheckResult, String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(6))
        .build()
        .map_err(|e| e.to_string())?;

    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let mut last_err = String::from("Нет ответа от сервера обновлений");
    for base in MANIFEST_URLS {
        let url = format!("{base}?t={ts}");
        match client
            .get(&url)
            .header("Cache-Control", "no-cache")
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() => {
                let manifest: RemoteManifest = resp.json().await.map_err(|e| e.to_string())?;
                return Ok(UpdateCheckResult {
                    available: manifest.pc_build > LOCAL_PC_BUILD,
                    local_build: LOCAL_PC_BUILD,
                    remote_build: manifest.pc_build,
                    notes: manifest.notes,
                    pc_exe_url: manifest.pc_exe_url,
                    plugin_url: manifest.plugin_url,
                });
            }
            Ok(resp) => last_err = format!("HTTP {}", resp.status()),
            Err(e) => last_err = e.to_string(),
        }
    }
    Err(last_err)
}

#[tauri::command]
pub async fn install_pc_update(
    app: AppHandle,
    exe_url: String,
    plugin_url: Option<String>,
) -> Result<String, String> {
    let current_exe = env::current_exe().map_err(|e| e.to_string())?;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(120))
        .build()
        .map_err(|e| e.to_string())?;

    let _ = app.emit("update-progress", 2u8);
    let resp = client
        .get(&exe_url)
        .header("Cache-Control", "no-cache")
        .send()
        .await
        .map_err(|e| format!("Ошибка скачивания: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Сервер вернул HTTP {}", resp.status()));
    }

    let total = resp.content_length().unwrap_or(14_500_000);
    let tmp_exe = env::temp_dir().join("Zekam_update_new.exe");
    let mut file = File::create(&tmp_exe).map_err(|e| e.to_string())?;
    let mut downloaded: u64 = 0;
    let mut last_pct: u8 = 2;
    let mut first_two = [0u8; 2];
    let mut stream = resp.bytes_stream();

    while let Some(chunk_res) = stream.next().await {
        let chunk = chunk_res.map_err(|e| format!("Сбой загрузки: {e}"))?;
        if downloaded == 0 && chunk.len() >= 2 {
            first_two[0] = chunk[0];
            first_two[1] = chunk[1];
        }
        file.write_all(&chunk).map_err(|e| e.to_string())?;
        downloaded += chunk.len() as u64;
        let pct = ((downloaded * 92) / total.max(1)).min(95) as u8;
        if pct >= last_pct + 2 {
            last_pct = pct;
            let _ = app.emit("update-progress", pct);
        }
    }
    file.flush().map_err(|e| e.to_string())?;
    drop(file);

    // Sanity check: must be a real Windows PE executable (> 5 MB, starts with "MZ")
    if downloaded < 5_000_000 || first_two != [b'M', b'Z'] {
        let _ = std::fs::remove_file(&tmp_exe);
        return Err("Скачанный файл повреждён — обновление отменено".to_string());
    }

    // Also silently update BetterDiscord plugin if installed!
    if let Some(p_url) = plugin_url {
        if let Ok(appdata) = env::var("APPDATA") {
            let bd_plugin = PathBuf::from(appdata)
                .join("BetterDiscord")
                .join("plugins")
                .join("ZekamDiscord.plugin.js");
            if bd_plugin.exists() {
                if let Ok(r) = client.get(&p_url).send().await {
                    if r.status().is_success() {
                        if let Ok(txt) = r.text().await {
                            if txt.contains("@name ZekamDiscord") {
                                let _ = std::fs::write(&bd_plugin, txt);
                            }
                        }
                    }
                }
            }
        }
    }

    let _ = app.emit("update-progress", 99u8);

    // Spawn self-swap updater script (handles both normal folders and UAC-protected Program Files!)
    let pid = std::process::id();
    let script_path = env::temp_dir().join("zekam_self_update.ps1");
    let dst_str = current_exe.to_string_lossy().replace('\'', "''");
    let src_str = tmp_exe.to_string_lossy().replace('\'', "''");
    let work_dir = current_exe
        .parent()
        .map(|p| p.to_string_lossy().replace('\'', "''"))
        .unwrap_or_default();

    let ps_script = format!(
        r#"$ErrorActionPreference = 'SilentlyContinue'
$pidToWait = {pid}
for ($i = 0; $i -lt 40; $i++) {{
    if (-not (Get-Process -Id $pidToWait -ErrorAction SilentlyContinue)) {{ break }}
    Start-Sleep -Milliseconds 150
}}
$src = '{src_str}'
$dst = '{dst_str}'
$ok = $false
try {{
    Copy-Item -Path $src -Destination $dst -Force -ErrorAction Stop
    $ok = $true
}} catch {{
    # If installed in Program Files, request UAC elevation cleanly to replace Zekam.exe
    $elevCmd = "Copy-Item -Path '$src' -Destination '$dst' -Force"
    Start-Process powershell -ArgumentList "-NoProfile -WindowStyle Hidden -Command `"$elevCmd`"" -Verb RunAs -Wait
    $ok = $true
}}
Remove-Item -Path $src -Force -ErrorAction SilentlyContinue
Start-Process -FilePath $dst -WorkingDirectory '{work_dir}'
"#
    );
    std::fs::write(&script_path, ps_script).map_err(|e| e.to_string())?;

    let mut cmd = Command::new("powershell");
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.args([
        "-NoProfile",
        "-ExecutionPolicy",
        "Bypass",
        "-WindowStyle",
        "Hidden",
        "-File",
        &script_path.to_string_lossy(),
    ])
    .spawn()
    .map_err(|e| format!("Не удалось запустить установщик обновления: {e}"))?;

    // Exit cleanly so the script swaps Zekam.exe and relaunches immediately!
    let app_clone = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(250));
        app_clone.exit(0);
    });

    Ok("Обновляем и перезапускаем Zekam...".to_string())
}

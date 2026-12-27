use serde::Serialize;
use std::env::consts::OS;
use std::fs::write;
use std::process::Command;
use std::{env, path::PathBuf};
use tauri::path::BaseDirectory;
use tauri::Emitter;
use tauri::{AppHandle, Manager};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;
#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

const SOFTCAM_CLSID: &str = "{7CE53ADD-BFF6-4B6F-8E16-1F9C6F9189C2}";
const ZEKAM_DISCORD_PLUGIN_JS: &str = include_str!("../plugins/ZekamDiscord.plugin.js");

#[derive(Clone, Serialize)]
struct Progress {
    message: String,
    percent: u8,
}

const REQUIRED_FILES: &[&str] = &["softcam.dll"];

#[tauri::command]
pub async fn init_installer(handle: AppHandle) {
    report(&handle, "Проверка компонентов Zekam...", 5);
    let (ok, missing) = check_required_files(&handle);
    if ok {
        report(&handle, "Все необходимые файлы найдены ✓", 20);
    } else {
        report(&handle, &format!("Не найдены файлы: {:?}", missing), 10);
    }

    report(&handle, "Проверка библиотек Microsoft Visual C++...", 35);
    if check_msvc(&handle).await {
        report(&handle, "Библиотеки MSVC уже установлены ✓", 60);
    } else {
        report(&handle, "Установка библиотек MSVC...", 40);
        match install_msvc(&handle).await {
            Ok(_) => report(&handle, "Библиотеки MSVC успешно установлены ✓", 60),
            Err(e) => report(&handle, &format!("Ошибка MSVC: {}", e), 40),
        }
    }

    report(&handle, "Проверка драйвера виртуальной веб-камеры...", 75);
    if check_softcam_registered() {
        report(&handle, "Виртуальная камера зарегистрирована ✓", 100);
    } else {
        report(&handle, "Регистрация виртуальной камеры softcam.dll...", 85);
        match register_driver(&handle).await {
            Ok(_) => report(&handle, "Виртуальная камера успешно установлена ✓", 100),
            Err(e) => report(&handle, &format!("Ошибка регистрации: {}", e), 85),
        };
    }
    report(&handle, "Готово! Запуск Zekam...", 100);
    let _ = handle.emit("close-installer", true);
}

fn get_file_path(handle: &AppHandle, file: &str) -> PathBuf {
    let exe_dir = env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()));
    if let Some(ref dir) = exe_dir {
        let direct = dir.join(file);
        if direct.exists() {
            return direct;
        }
    }
    handle
        .path()
        .resolve(file, BaseDirectory::Resource)
        .unwrap_or_else(|_| exe_dir.unwrap_or_default().join(file))
}

fn report(handle: &AppHandle, msg: &str, pct: u8) {
    println!("[Installer] {}", msg);
    let _ = handle.emit(
        "installer-progress",
        Progress {
            message: msg.to_string(),
            percent: pct,
        },
    );
}

async fn download_file(url: &str, dest: &PathBuf) -> Result<(), String> {
    let bytes = reqwest::get(url)
        .await
        .map_err(|e| e.to_string())?
        .bytes()
        .await
        .map_err(|e| e.to_string())?;
    write(dest, bytes).map_err(|e| e.to_string())?;
    Ok(())
}

fn check_required_files(handle: &AppHandle) -> (bool, Vec<String>) {
    let mut missing = Vec::new();
    for file in REQUIRED_FILES {
        let path = get_file_path(handle, file);
        if !path.exists() {
            missing.push(file.to_string());
        }
    }
    (missing.is_empty(), missing)
}

async fn check_msvc(_handle: &AppHandle) -> bool {
    if OS == "win32" {
        return false;
    }
    let mut cmd = Command::new("reg");
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let Ok(output) = cmd
        .args([
            "query",
            r"HKLM\SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\x64",
            "/v",
            "Version",
        ])
        .output()
    else {
        return false;
    };

    let formatted = String::from_utf8_lossy(&output.stdout);
    if let Some(version) = formatted.split_whitespace().find(|s| s.starts_with('v')) {
        let major: u32 = version
            .trim_start_matches('v')
            .split('.')
            .next()
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        major >= 14
    } else {
        false
    }
}

async fn install_msvc(handle: &tauri::AppHandle) -> Result<bool, String> {
    let url = "https://aka.ms/vs/17/release/vc_redist.x64.exe";
    let dest = std::env::temp_dir().join("vc_redist.x64.exe");

    report(handle, "Скачивание Visual C++ Redistributable x64...", 45);
    download_file(url, &dest).await?;

    report(handle, "Установка Visual C++ Redistributable...", 52);
    let status = Command::new(&dest)
        .args(["/install", "/quiet", "/norestart"])
        .status()
        .map_err(|e| e.to_string())?;

    if status.success()
        || status.code().unwrap_or(-1) == 1638
        || status.code().unwrap_or(-1) == 3010
    {
        Ok(true)
    } else {
        Err(format!("Код выхода установщика: {}", status))
    }
}

pub fn check_softcam_registered() -> bool {
    let mut cmd = Command::new("reg");
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let output = cmd
        .args([
            "query",
            r"HKCR\CLSID\{860BB310-5D01-11d0-BD3B-00A0C911CE86}\Instance",
            "/s",
        ])
        .output();

    if let Ok(out) = output {
        let txt = String::from_utf8_lossy(&out.stdout);
        let upper = txt.to_uppercase();
        return upper.contains(SOFTCAM_CLSID) || txt.contains("AWC Virtual Cam");
    }

    false
}

#[tauri::command]
pub fn check_virtual_cam_registered() -> bool {
    check_softcam_registered()
}

fn betterdiscord_plugins_dir() -> Option<PathBuf> {
    let appdata = env::var("APPDATA").ok()?;
    Some(PathBuf::from(appdata).join("BetterDiscord").join("plugins"))
}

#[tauri::command]
pub fn check_betterdiscord_plugin() -> bool {
    let Some(dir) = betterdiscord_plugins_dir() else {
        return false;
    };
    dir.join("ZekamDiscord.plugin.js").exists()
}

#[tauri::command]
pub fn install_betterdiscord_plugin() -> Result<String, String> {
    let Some(dir) = betterdiscord_plugins_dir() else {
        return Err("Не найдена папка %APPDATA%".to_string());
    };
    if !dir.exists() {
        std::fs::create_dir_all(&dir).map_err(|e| format!("Не удалось создать папку BetterDiscord: {e}"))?;
    }

    // Remove legacy split plugins so BetterDiscord never fires duplicate hooks or double SoundFX!
    let _ = std::fs::remove_file(dir.join("ZekamSoundFX.plugin.js"));
    let _ = std::fs::remove_file(dir.join("CameraQualityController.plugin.js"));

    let target = dir.join("ZekamDiscord.plugin.js");
    std::fs::write(&target, ZEKAM_DISCORD_PLUGIN_JS)
        .map_err(|e| format!("Не удалось записать плагин: {e}"))?;

    Ok("Плагин ZekamDiscord установлен! Включи его в BetterDiscord → Плагины (или Ctrl+R в Discord)".to_string())
}

#[tauri::command]
pub async fn reinstall_driver(handle: AppHandle) -> Result<String, String> {
    register_driver(&handle).await?;
    Ok("Виртуальная камера перерегистрирована".to_string())
}

async fn register_driver(handle: &AppHandle) -> Result<(), String> {
    if OS != "windows" {
        return Ok(());
    }

    let dll_path = get_file_path(handle, "softcam.dll");
    report(handle, "Регистрация softcam.dll...", 90);

    let mut cmd = Command::new("regsvr32");
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let status = cmd
        .args(["/s", dll_path.to_str().unwrap()])
        .status()
        .map_err(|e| e.to_string())?;

    if status.success() {
        return Ok(());
    }

    let ps_cmd = format!(
        "Start-Process regsvr32 -ArgumentList '/s \"{}\"' -Verb RunAs -WindowStyle Hidden -Wait",
        dll_path.display()
    );

    let mut psc = Command::new("powershell");
    #[cfg(target_os = "windows")]
    psc.creation_flags(CREATE_NO_WINDOW);

    let status = psc
        .args(["-NoProfile", "-Command", &ps_cmd])
        .status()
        .map_err(|e| e.to_string())?;

    if status.success() {
        Ok(())
    } else {
        Err("Не удалось зарегистрировать softcam.dll (нужны права администратора)".to_string())
    }
}

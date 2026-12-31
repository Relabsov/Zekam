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
const DSHOW_INSTANCE_KEY: &str =
    r"HKLM\SOFTWARE\Classes\CLSID\{860BB310-5D01-11d0-BD3B-00A0C911CE86}\Instance\AWC Virtual Cam";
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
    if check_msvc_sync() {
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

fn check_msvc_sync() -> bool {
    if OS != "windows" {
        return true;
    }
    let mut cmd = Command::new("reg");
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let Ok(output) = cmd
        .args([
            "query",
            r"HKLM\SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\x64",
            "/v",
            "Installed",
            "/reg:64",
        ])
        .output()
    else {
        return false;
    };

    if !output.status.success() {
        return false;
    }
    let txt = String::from_utf8_lossy(&output.stdout);
    txt.contains("0x1")
}

async fn install_msvc(handle: &tauri::AppHandle) -> Result<bool, String> {
    let url = "https://aka.ms/vs/17/release/vc_redist.x64.exe";
    let dest = std::env::temp_dir().join("vc_redist.x64.exe");

    report(handle, "Скачивание Visual C++ Redistributable x64...", 45);
    download_file(url, &dest).await?;

    report(handle, "Установка Visual C++ Redistributable...", 52);
    let ps_cmd = format!(
        "Start-Process '{}' -ArgumentList '/install /quiet /norestart' -Verb RunAs -WindowStyle Hidden -Wait",
        dest.display().to_string().replace('\'', "''")
    );
    let mut cmd = Command::new("powershell");
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let status = cmd
        .args(["-NoProfile", "-Command", &ps_cmd])
        .status()
        .map_err(|e| e.to_string())?;

    if status.success() || check_msvc_sync() {
        Ok(true)
    } else {
        Err(format!("Код выхода установщика VC++: {}", status))
    }
}

/// Strictly verifies BOTH:
/// 1) COM InprocServer32 for softcam CLSID exists AND points to an existing softcam.dll on disk
/// 2) DirectShow Video Capture Instance key has FilterData + matching CLSID (never fooled by empty stub keys!)
pub fn check_softcam_registered() -> bool {
    if OS != "windows" {
        return true;
    }
    // 1. Check InprocServer32 and verify the referenced softcam.dll file actually exists!
    let mut cmd1 = Command::new("reg");
    #[cfg(target_os = "windows")]
    cmd1.creation_flags(CREATE_NO_WINDOW);

    let Ok(inproc) = cmd1
        .args([
            "query",
            &format!(r"HKLM\SOFTWARE\Classes\CLSID\{SOFTCAM_CLSID}\InprocServer32"),
            "/ve",
            "/reg:64",
        ])
        .output()
    else {
        return false;
    };
    if !inproc.status.success() {
        return false;
    }
    let inproc_txt = String::from_utf8_lossy(&inproc.stdout);
    let dll_path_str = inproc_txt
        .lines()
        .find_map(|line| {
            let idx = line.find("REG_SZ")?;
            Some(line[(idx + 6)..].trim().trim_matches('"').to_string())
        })
        .unwrap_or_default();
    if dll_path_str.is_empty() || !PathBuf::from(&dll_path_str).exists() {
        return false;
    }

    // 2. Check DirectShow Video Capture Instance has FilterData + CLSID
    let mut cmd2 = Command::new("reg");
    #[cfg(target_os = "windows")]
    cmd2.creation_flags(CREATE_NO_WINDOW);

    let Ok(inst) = cmd2
        .args([
            "query",
            r"HKLM\SOFTWARE\Classes\CLSID\{860BB310-5D01-11d0-BD3B-00A0C911CE86}\Instance",
            "/s",
            "/reg:64",
        ])
        .output()
    else {
        return false;
    };
    if !inst.status.success() {
        return false;
    }
    let inst_txt = String::from_utf8_lossy(&inst.stdout);
    inst_txt.to_uppercase().contains(SOFTCAM_CLSID) && inst_txt.contains("FilterData")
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
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("Не удалось создать папку BetterDiscord: {e}"))?;
    }

    let _ = std::fs::remove_file(dir.join("ZekamSoundFX.plugin.js"));
    let _ = std::fs::remove_file(dir.join("CameraQualityController.plugin.js"));

    let target = dir.join("ZekamDiscord.plugin.js");
    std::fs::write(&target, ZEKAM_DISCORD_PLUGIN_JS)
        .map_err(|e| format!("Не удалось записать плагин: {e}"))?;

    Ok("Плагин ZekamDiscord установлен! Включи его в BetterDiscord → Плагины (или Ctrl+R в Discord)".to_string())
}

#[tauri::command]
pub async fn reinstall_driver(handle: AppHandle) -> Result<String, String> {
    if !check_msvc_sync() {
        let _ = install_msvc(&handle).await;
    }
    register_driver(&handle).await?;
    if check_softcam_registered() {
        Ok("Виртуальная камера Zekam зарегистрирована ✓ Перезапусти Discord/OBS, чтобы увидеть её в списке".to_string())
    } else {
        Err("Драйвер не появился в реестре — попробуй запустить Zekam от имени администратора".to_string())
    }
}

async fn register_driver(handle: &AppHandle) -> Result<(), String> {
    if OS != "windows" {
        return Ok(());
    }

    let dll_path = get_file_path(handle, "softcam.dll");
    if !dll_path.exists() {
        return Err(format!("Файл softcam.dll не найден по пути {}", dll_path.display()));
    }
    let dll_dir = dll_path
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));

    report(handle, "Регистрация softcam.dll...", 90);

    // Try direct registration first (if already running as admin), WITH current_dir = dll_dir
    // so regsvr32 always finds msvcp140.dll & vcruntime140.dll right next to softcam.dll!
    let mut cmd = Command::new("regsvr32");
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let direct_ok = cmd
        .current_dir(&dll_dir)
        .args(["/s", &dll_path.to_string_lossy()])
        .status()
        .map(|s| s.success())
        .unwrap_or(false);

    if direct_ok && check_softcam_registered() {
        let mut rcmd = Command::new("reg");
        #[cfg(target_os = "windows")]
        rcmd.creation_flags(CREATE_NO_WINDOW);
        let _ = rcmd
            .args(["add", DSHOW_INSTANCE_KEY, "/v", "FriendlyName", "/t", "REG_SZ", "/d", "Zekam", "/f", "/reg:64"])
            .status();
        return Ok(());
    }

    // Elevated single UAC script: regsvr32 with WorkingDirectory = dll_dir + rename FriendlyName to "Zekam"
    let script_path = env::temp_dir().join("zekam_reg_cam.ps1");
    let dll_esc = dll_path.display().to_string().replace('\'', "''");
    let dir_esc = dll_dir.display().to_string().replace('\'', "''");
    let script_body = format!(
        r#"$ErrorActionPreference = 'Continue'
Set-Location '{dir_esc}'
$p = Start-Process -FilePath "$env:SystemRoot\System32\regsvr32.exe" -ArgumentList '/s "{dll_esc}"' -WorkingDirectory '{dir_esc}' -Wait -PassThru
& "$env:SystemRoot\System32\reg.exe" add '{DSHOW_INSTANCE_KEY}' /v FriendlyName /t REG_SZ /d 'Zekam' /f /reg:64 | Out-Null
& "$env:SystemRoot\System32\reg.exe" add 'HKLM\SOFTWARE\Classes\CLSID\{SOFTCAM_CLSID}' /ve /t REG_SZ /d 'Zekam' /f /reg:64 | Out-Null
exit $p.ExitCode
"#
    );
    let _ = std::fs::write(&script_path, script_body);

    let ps_cmd = format!(
        "Start-Process powershell.exe -ArgumentList '-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File \"{}\"' -Verb RunAs -WindowStyle Hidden -Wait",
        script_path.display().to_string().replace('\'', "''")
    );

    let mut psc = Command::new("powershell");
    #[cfg(target_os = "windows")]
    psc.creation_flags(CREATE_NO_WINDOW);

    let status = psc
        .args(["-NoProfile", "-Command", &ps_cmd])
        .status()
        .map_err(|e| e.to_string())?;

    let _ = std::fs::remove_file(&script_path);

    if status.success() && check_softcam_registered() {
        Ok(())
    } else {
        Err("Не удалось зарегистрировать softcam.dll (нужны права администратора и Visual C++ x64)".to_string())
    }
}

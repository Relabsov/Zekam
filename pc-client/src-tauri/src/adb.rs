use serde::Serialize;
use std::{env, path::PathBuf};
use tauri::path::BaseDirectory;
use tauri::{AppHandle, Manager};
use tokio::process::Command;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Clone, Serialize, Debug)]
pub struct Device {
    id: String,
    model: String,
    state: String,
}

fn new_adb_cmd(adb_path: PathBuf) -> Command {
    let mut cmd = Command::new(adb_path);
    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

#[tauri::command]
pub async fn adb_get_devices(handle: AppHandle) -> Vec<Device> {
    let adb = get_file_path(&handle, "adb/adb.exe");
    let Ok(output) = new_adb_cmd(adb).arg("devices").output().await else {
        return Vec::new();
    };
    let output_str = String::from_utf8_lossy(&output.stdout);
    let mut devices = Vec::new();
    for line in output_str.lines().skip(1) {
        let trimmed = line.trim();
        if !trimmed.is_empty() {
            let mut parts = trimmed.split_whitespace();
            let id = parts.next().unwrap_or("");
            let state = parts.next().unwrap_or("");
            if id.is_empty() {
                continue;
            }
            if state == "unauthorized" {
                devices.push(Device {
                    id: id.to_string(),
                    model: "Разреши отладку на экране телефона!".to_string(),
                    state: "unauthorized".to_string(),
                });
                continue;
            }
            if state == "offline" {
                devices.push(Device {
                    id: id.to_string(),
                    model: "Переподключи USB-кабель (offline)".to_string(),
                    state: "offline".to_string(),
                });
                continue;
            }
            if state != "device" {
                continue;
            }
            let model_out = new_adb_cmd(get_file_path(&handle, "adb/adb.exe"))
                .args(["-s", id, "shell", "getprop", "ro.product.model"])
                .output()
                .await;
            let model = model_out
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .unwrap_or_else(|_| id.to_string());
            devices.push(Device {
                id: id.to_string(),
                model: if model.is_empty() { id.to_string() } else { model },
                state: "device".to_string(),
            });
        }
    }
    devices
}

#[tauri::command]
pub async fn adb_connect_device(
    handle: AppHandle,
    device_id: String,
    device_model: String,
) -> Result<String, String> {
    let _ = adb_disconnect_device(&handle, &device_id, &device_model).await;

    let adb = get_file_path(&handle, "adb/adb.exe");

    let output_8080 = new_adb_cmd(adb.clone())
        .args(["-s", &device_id, "forward", "tcp:8080", "tcp:8080"])
        .output()
        .await
        .map_err(|e| format!("Ошибка проброса порта 8080 (ADB): {}", e))?;

    let output_8554 = new_adb_cmd(adb)
        .args(["-s", &device_id, "forward", "tcp:8554", "tcp:8554"])
        .output()
        .await
        .map_err(|e| format!("Ошибка проброса порта 8554 (ADB): {}", e))?;

    if output_8080.status.success() && output_8554.status.success() {
        Ok(format!("USB-туннель готов: {}", device_model))
    } else {
        let err_8080 = String::from_utf8_lossy(&output_8080.stderr);
        let err_8554 = String::from_utf8_lossy(&output_8554.stderr);
        Err(format!(
            "Устройство {} не готово: {} {}",
            device_model, err_8080, err_8554
        ))
    }
}

pub async fn adb_disconnect_device(
    handle: &AppHandle,
    device_id: &str,
    device_model: &str,
) -> Result<String, String> {
    let adb = get_file_path(handle, "adb/adb.exe");

    let remove_port = |port: &'static str| {
        let adb_path = adb.clone();
        let dev_id = device_id.to_string();
        async move {
            let output = new_adb_cmd(adb_path)
                .args(["-s", &dev_id, "forward", "--remove", port])
                .output()
                .await
                .map_err(|e| format!("ADB error: {}", e))?;

            if output.status.success() {
                Ok(())
            } else {
                let stderr = String::from_utf8_lossy(&output.stderr);
                if stderr.contains("not found") {
                    Ok(())
                } else {
                    Err(stderr.to_string())
                }
            }
        }
    };

    let (res_8080, res_8554) = tokio::join!(remove_port("tcp:8080"), remove_port("tcp:8554"));

    match (res_8080, res_8554) {
        (Ok(_), Ok(_)) => Ok(format!("Устройство {} отключено", device_model)),
        (Err(e1), Err(e2)) => Err(format!("Ошибка отключения {}: {}; {}", device_model, e1, e2)),
        (Err(e), _) | (_, Err(e)) => Err(format!("Ошибка отключения {}: {}", device_model, e)),
    }
}

#[tauri::command]
pub async fn adb_restart_server(handle: AppHandle) -> Result<String, String> {
    let adb = get_file_path(&handle, "adb/adb.exe");
    let _ = new_adb_cmd(adb.clone()).arg("kill-server").output().await;
    let out = new_adb_cmd(adb)
        .arg("start-server")
        .output()
        .await
        .map_err(|e| format!("Не удалось перезапустить ADB: {e}"))?;
    if out.status.success() {
        Ok("ADB перезапущен — обнови список USB ↻".to_string())
    } else {
        Err("Ошибка перезапуска ADB".to_string())
    }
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

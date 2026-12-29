// webcam.rs — Native Windows Media Foundation local/USB webcam capture (zero extra DLLs!).
// Feeds any laptop or USB webcam straight into Zekam's AI Studio, Free Transform,
// Discord Soundboard FX, and Virtual Camera pipeline, with automatic self-loop protection.

use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalWebcamInfo {
    pub id: String,
    pub name: String,
}

#[cfg(target_os = "windows")]
mod imp {
    use super::LocalWebcamInfo;
    use crate::sender::{
        build_small_ui_rgb, current_preview_interval, is_session_active, push_pc_log,
        set_stream_connected, should_render_preview, spawn_ui_encoder, StreamEndedPayload,
        StreamStats,
    };
    use crate::transform::{is_frozen, process_bgr_frame};
    use crate::vc::{
        get_virtual_cam_name, is_cam_running, push_frame, recycle_frame_buf, take_pooled_frame_buf,
        ProcessedFrame,
    };
    use std::ffi::c_void;
    use std::time::{Duration, Instant};
    use tauri::{AppHandle, Emitter};
    use windows::core::{Interface, GUID};
    use windows::Win32::Media::MediaFoundation::{
        IMFActivate, IMFAttributes, IMFMediaBuffer, IMFMediaSource, IMFMediaType, IMFSample,
        IMFSourceReader, MFCreateAttributes, MFCreateMediaType,
        MFCreateSourceReaderFromMediaSource, MFEnumDeviceSources, MFShutdown, MFStartup,
        MFMediaType_Video, MFVideoFormat_RGB24, MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME,
        MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
        MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK, MF_MT_DEFAULT_STRIDE,
        MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
        MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING,
    };
    const MF_API_VERSION: u32 = 0x0002_0070;
    const MF_STARTUP_NOSOCKET: u32 = 1;
    const FIRST_VIDEO_STREAM: u32 = 0xFFFF_FFFC;
    const FLAG_END_OF_STREAM: u32 = 0x0000_0002;
    use windows::Win32::System::Com::{
        CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_MULTITHREADED,
    };

    struct ComMfGuard {
        com_init: bool,
        mf_init: bool,
    }

    impl ComMfGuard {
        fn init() -> Result<Self, String> {
            unsafe {
                let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
                let com_init = hr.is_ok();
                if let Err(e) = MFStartup(MF_API_VERSION, MF_STARTUP_NOSOCKET) {
                    if com_init {
                        CoUninitialize();
                    }
                    return Err(format!("MFStartup failed: {e}"));
                }
                Ok(Self {
                    com_init,
                    mf_init: true,
                })
            }
        }
    }

    impl Drop for ComMfGuard {
        fn drop(&mut self) {
            unsafe {
                if self.mf_init {
                    let _ = MFShutdown();
                }
                if self.com_init {
                    CoUninitialize();
                }
            }
        }
    }

    unsafe fn read_mf_string(attr: &IMFAttributes, key: &GUID) -> Option<String> {
        let len = unsafe { attr.GetStringLength(key).ok()? } as usize;
        let mut buf = vec![0u16; len + 2];
        let mut written = 0u32;
        unsafe { attr.GetString(key, &mut buf, Some(&mut written)).ok()? };
        let end = buf.iter().position(|&c| c == 0).unwrap_or(written as usize);
        Some(String::from_utf16_lossy(&buf[..end]))
    }

    fn is_own_virtual_cam(name: &str, own_vcam_lower: &str) -> bool {
        let lower = name.trim().to_ascii_lowercase();
        lower == "zekam"
            || lower == "awc virtual cam"
            || (!own_vcam_lower.is_empty() && lower == own_vcam_lower)
    }

    fn enum_activates() -> Result<Vec<IMFActivate>, String> {
        unsafe {
            let mut attrs: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut attrs, 1).map_err(|e| format!("MFCreateAttributes: {e}"))?;
            let attrs = attrs.ok_or_else(|| "MFCreateAttributes returned null".to_string())?;
            attrs
                .SetGUID(
                    &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
                    &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
                )
                .map_err(|e| format!("SetGUID: {e}"))?;

            let mut ptr: *mut Option<IMFActivate> = std::ptr::null_mut();
            let mut count = 0u32;
            MFEnumDeviceSources(&attrs, &mut ptr, &mut count)
                .map_err(|e| format!("MFEnumDeviceSources: {e}"))?;

            let mut out = Vec::with_capacity(count as usize);
            if !ptr.is_null() && count > 0 {
                let slice = std::slice::from_raw_parts_mut(ptr, count as usize);
                for slot in slice.iter_mut() {
                    if let Some(act) = slot.take() {
                        out.push(act);
                    }
                }
                CoTaskMemFree(Some(ptr as *const c_void));
            }
            Ok(out)
        }
    }

    pub fn list_webcams_impl() -> Result<Vec<LocalWebcamInfo>, String> {
        let _guard = ComMfGuard::init()?;
        let own_lower = get_virtual_cam_name().trim().to_ascii_lowercase();
        let activates = enum_activates()?;
        let mut list = Vec::new();
        for (idx, act) in activates.iter().enumerate() {
            let Ok(attr) = act.cast::<IMFAttributes>() else {
                continue;
            };
            let name = unsafe { read_mf_string(&attr, &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME) }
                .unwrap_or_else(|| format!("Camera #{}", idx + 1));
            if is_own_virtual_cam(&name, &own_lower) {
                continue;
            }
            let id = unsafe {
                read_mf_string(
                    &attr,
                    &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK,
                )
            }
            .unwrap_or_else(|| idx.to_string());
            list.push(LocalWebcamInfo { id, name });
        }
        Ok(list)
    }

    fn unpack_u64(v: u64) -> (u32, u32) {
        ((v >> 32) as u32, (v & 0xFFFF_FFFF) as u32)
    }

    unsafe fn select_best_native_type(
        reader: &IMFSourceReader,
        target_w: u32,
        target_h: u32,
        target_fps: u32,
    ) {
        let stream_id = FIRST_VIDEO_STREAM;
        let mut best: Option<(i64, IMFMediaType)> = None;
        for idx in 0..256u32 {
            let Ok(mt) = (unsafe { reader.GetNativeMediaType(stream_id, idx) }) else {
                break;
            };
            let Ok(size_u64) = (unsafe { mt.GetUINT64(&MF_MT_FRAME_SIZE) }) else {
                continue;
            };
            let (w, h) = unpack_u64(size_u64);
            if w == 0 || h == 0 || w > 3840 || h > 2160 {
                continue;
            }
            let fps = unsafe { mt.GetUINT64(&MF_MT_FRAME_RATE) }
                .ok()
                .map(|r| {
                    let (n, d) = unpack_u64(r);
                    if d > 0 {
                        (n as f32 / d as f32).round() as u32
                    } else {
                        30
                    }
                })
                .unwrap_or(30);

            // Prefer exact or closest <= target resolution, and highest FPS up to target_fps!
            let res_diff = (w as i64 - target_w as i64).abs() + (h as i64 - target_h as i64).abs();
            let over_penalty = if w > target_w || h > target_h { 1500 } else { 0 };
            let fps_bonus = (fps.min(target_fps) as i64) * 35;
            let score = fps_bonus - res_diff - over_penalty;

            if best.as_ref().map(|(s, _)| score > *s).unwrap_or(true) {
                best = Some((score, mt));
            }
        }
        if let Some((_, best_mt)) = best {
            let _ = unsafe { reader.SetCurrentMediaType(stream_id, None, &best_mt) };
        }
    }

    pub fn run_webcam_impl(
        app: AppHandle,
        spec: String,
        session_id: u64,
    ) {
        // Spec format: "<device_id>|<width>x<height>@<fps>" (or plain device_id)
        let (device_id, target_w, target_h, target_fps) = {
            let mut parts = spec.splitn(2, '|');
            let id = parts.next().unwrap_or("").to_string();
            let mut w = 1920u32;
            let mut h = 1080u32;
            let mut fps = 60u32;
            if let Some(meta) = parts.next() {
                let mut mp = meta.split('@');
                if let Some(res) = mp.next() {
                    let mut rp = res.split('x');
                    if let (Some(ws), Some(hs)) = (rp.next(), rp.next()) {
                        w = ws.parse().unwrap_or(1920);
                        h = hs.parse().unwrap_or(1080);
                    }
                }
                if let Some(fs) = mp.next() {
                    fps = fs.parse().unwrap_or(60);
                }
            }
            (id, w, h, fps)
        };

        let _guard = match ComMfGuard::init() {
            Ok(g) => g,
            Err(e) => {
                emit_err(&app, session_id, format!("Media Foundation ошибка: {e}"));
                return;
            }
        };

        let own_lower = get_virtual_cam_name().trim().to_ascii_lowercase();
        let activates = match enum_activates() {
            Ok(v) => v,
            Err(e) => {
                emit_err(&app, session_id, format!("Не удалось найти камеры: {e}"));
                return;
            }
        };

        let mut chosen_act: Option<IMFActivate> = None;
        let mut chosen_name = String::from("Webcam");
        for act in activates {
            let Ok(attr) = act.cast::<IMFAttributes>() else {
                continue;
            };
            let name = unsafe { read_mf_string(&attr, &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME) }
                .unwrap_or_else(|| "Webcam".to_string());
            if is_own_virtual_cam(&name, &own_lower) {
                continue;
            }
            let sym = unsafe {
                read_mf_string(
                    &attr,
                    &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK,
                )
            }
            .unwrap_or_default();

            if device_id.is_empty() || sym == device_id || name == device_id {
                chosen_name = name;
                chosen_act = Some(act);
                break;
            }
        }

        let Some(act) = chosen_act else {
            emit_err(&app, session_id, "Выбранная камера не найдена".to_string());
            return;
        };

        let stream_id = FIRST_VIDEO_STREAM;
        let (source, reader, width, height, stride) = unsafe {
            let source: IMFMediaSource = match act.ActivateObject() {
                Ok(s) => s,
                Err(e) => {
                    emit_err(
                        &app,
                        session_id,
                        format!("Камера занята другим приложением ({e})"),
                    );
                    return;
                }
            };

            let mut reader_attrs: Option<IMFAttributes> = None;
            let _ = MFCreateAttributes(&mut reader_attrs, 1);
            if let Some(ref ra) = reader_attrs {
                let _ = ra.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1);
            }

            let reader: IMFSourceReader =
                match MFCreateSourceReaderFromMediaSource(&source, reader_attrs.as_ref()) {
                    Ok(r) => r,
                    Err(e) => {
                        let _ = source.Shutdown();
                        emit_err(&app, session_id, format!("Ошибка открытия камеры: {e}"));
                        return;
                    }
                };

            select_best_native_type(&reader, target_w, target_h, target_fps);

            if let Ok(rgb_mt) = MFCreateMediaType() {
                let _ = rgb_mt.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video);
                let _ = rgb_mt.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB24);
                let _ = reader.SetCurrentMediaType(stream_id, None, &rgb_mt);
            }

            let cur_mt = match reader.GetCurrentMediaType(stream_id) {
                Ok(m) => m,
                Err(e) => {
                    let _ = source.Shutdown();
                    emit_err(&app, session_id, format!("Формат камеры не поддерживается: {e}"));
                    return;
                }
            };

            let (w, h) = cur_mt
                .GetUINT64(&MF_MT_FRAME_SIZE)
                .map(unpack_u64)
                .unwrap_or((1280, 720));
            let stride = cur_mt
                .GetUINT32(&MF_MT_DEFAULT_STRIDE)
                .map(|v| v as i32)
                .unwrap_or((w * 3) as i32);

            (source, reader, w, h, stride)
        };

        push_pc_log(format!(
            "WEBCAM START session=#{session_id} name=\"{chosen_name}\" {width}x{height} stride={stride}"
        ));
        set_stream_connected(true);

        let ui_tx = spawn_ui_encoder(app.clone());
        let row_bytes = (width as usize) * 3;
        let frame_bytes = row_bytes * (height as usize);
        let abs_stride = stride.unsigned_abs() as usize;
        let bottom_up = stride < 0;

        let mut frames_in_sec = 0u32;
        let mut stats_timer = Instant::now();
        let mut last_ui_push = Instant::now() - Duration::from_secs(1);

        while is_session_active(session_id) {
            let mut actual_idx = 0u32;
            let mut flags = 0u32;
            let mut ts = 0i64;
            let mut sample_opt: Option<IMFSample> = None;

            let res = unsafe {
                reader.ReadSample(
                    stream_id,
                    0,
                    Some(&mut actual_idx),
                    Some(&mut flags),
                    Some(&mut ts),
                    Some(&mut sample_opt),
                )
            };

            if res.is_err() || (flags & FLAG_END_OF_STREAM) != 0 {
                break;
            }

            let Some(sample) = sample_opt else {
                continue;
            };

            frames_in_sec += 1;
            let preview_on = should_render_preview();
            let vcam_on = is_cam_running();
            let want_ui_now = preview_on && last_ui_push.elapsed() >= current_preview_interval();

            if vcam_on || want_ui_now || is_frozen() {
                let bgr_opt = unsafe {
                    let Ok(buf): Result<IMFMediaBuffer, _> = sample.ConvertToContiguousBuffer()
                    else {
                        continue;
                    };
                    let mut data_ptr = std::ptr::null_mut();
                    let mut cur_len = 0u32;
                    if buf.Lock(&mut data_ptr, None, Some(&mut cur_len)).is_err() {
                        continue;
                    }
                    let slice = std::slice::from_raw_parts(data_ptr, cur_len as usize);
                    let mut out = take_pooled_frame_buf(frame_bytes);
                    let src_stride = abs_stride.max(row_bytes);
                    let h_usize = height as usize;

                    if !bottom_up && src_stride == row_bytes && slice.len() >= frame_bytes {
                        out.copy_from_slice(&slice[..frame_bytes]);
                    } else {
                        for y in 0..h_usize {
                            let sy = if bottom_up { h_usize - 1 - y } else { y };
                            let s_off = sy * src_stride;
                            let d_off = y * row_bytes;
                            if s_off + row_bytes <= slice.len() {
                                out[d_off..d_off + row_bytes]
                                    .copy_from_slice(&slice[s_off..s_off + row_bytes]);
                            }
                        }
                    }
                    let _ = buf.Unlock();
                    Some(out)
                };

                if let Some(raw_bgr) = bgr_opt {
                    let (out_bgr, out_w, out_h) = process_bgr_frame(raw_bgr, width, height);
                    if want_ui_now {
                        let ui_frame = build_small_ui_rgb(&out_bgr, out_w, out_h);
                        if ui_tx.try_send(ui_frame).is_ok() {
                            last_ui_push = Instant::now();
                        }
                    }
                    if vcam_on {
                        push_frame(ProcessedFrame {
                            bgr: out_bgr,
                            width: out_w,
                            height: out_h,
                        });
                    } else {
                        recycle_frame_buf(out_bgr);
                    }
                }
            }

            let elapsed = stats_timer.elapsed().as_secs_f32();
            if elapsed >= 1.0 {
                let cur_fps = (frames_in_sec as f32 / elapsed * 10.0).round() / 10.0;
                let _ = app.emit(
                    "stream-stats",
                    StreamStats {
                        fps: cur_fps,
                        width,
                        height,
                        decoder: "Webcam MF".to_string(),
                        frozen: is_frozen(),
                        preview_active: preview_on,
                    },
                );
                frames_in_sec = 0;
                stats_timer = Instant::now();
            }
        }

        drop(ui_tx);
        drop(reader);
        unsafe {
            let _ = source.Shutdown();
        }

        if is_session_active(session_id) {
            set_stream_connected(false);
            let _ = app.emit(
                "stream-ended",
                StreamEndedPayload {
                    reason: "Камера отключена".to_string(),
                    unexpected: true,
                },
            );
        }
    }

    fn emit_err(app: &AppHandle, session_id: u64, reason: String) {
        if is_session_active(session_id) {
            set_stream_connected(false);
            let _ = app.emit(
                "stream-ended",
                StreamEndedPayload {
                    reason,
                    unexpected: true,
                },
            );
        }
    }
}

#[tauri::command]
pub fn list_local_webcams() -> Result<Vec<LocalWebcamInfo>, String> {
    #[cfg(target_os = "windows")]
    {
        imp::list_webcams_impl()
    }
    #[cfg(not(target_os = "windows"))]
    {
        Ok(Vec::new())
    }
}

pub fn run_local_webcam(app: tauri::AppHandle, spec: String, session_id: u64) {
    #[cfg(target_os = "windows")]
    {
        imp::run_webcam_impl(app, spec, session_id);
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (app, spec, session_id);
    }
}

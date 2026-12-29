// webcam.rs — Native Windows Media Foundation local/USB webcam capture (zero extra DLLs!).
// Properly inspects the active MF_MT_SUBTYPE and converts ANY webcam format
// (NV12, YUY2, I420/IYUV, RGB32/BGRA, RGB24, MJPG) via FFmpeg swscale / zune-jpeg
// straight into Zekam's AI Studio, Free Transform, Discord Soundboard FX & Virtual Camera.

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
    use ffmpeg_next as ff;
    use ffmpeg_sys_next as ffi;
    use std::ffi::c_void;
    use std::ptr;
    use std::time::{Duration, Instant};
    use tauri::{AppHandle, Emitter};
    use windows::core::{Interface, GUID};
    use windows::Win32::Media::MediaFoundation::{
        IMFActivate, IMFAttributes, IMFMediaBuffer, IMFMediaSource, IMFMediaType, IMFSample,
        IMFSourceReader, MFCreateAttributes, MFCreateMediaType,
        MFCreateSourceReaderFromMediaSource, MFEnumDeviceSources, MFShutdown, MFStartup,
        MFMediaType_Video, MFVideoFormat_I420, MFVideoFormat_IYUV, MFVideoFormat_MJPG,
        MFVideoFormat_NV12, MFVideoFormat_RGB24, MFVideoFormat_RGB32, MFVideoFormat_YUY2,
        MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME, MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
        MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
        MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK, MF_MT_DEFAULT_STRIDE,
        MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
        MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING,
    };
    use windows::Win32::System::Com::{
        CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_MULTITHREADED,
    };
    use zune_jpeg::JpegDecoder;

    const MF_API_VERSION: u32 = 0x0002_0070;
    const MF_STARTUP_NOSOCKET: u32 = 1;
    const FIRST_VIDEO_STREAM: u32 = 0xFFFF_FFFC;
    const FLAG_END_OF_STREAM: u32 = 0x0000_0002;

    #[derive(Clone, Copy, PartialEq, Debug)]
    enum CamPixFmt {
        Rgb24,
        Rgb32,
        Nv12,
        Yuy2,
        I420,
        Mjpg,
    }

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

    struct SwsGuard(*mut ffi::SwsContext);
    impl Drop for SwsGuard {
        fn drop(&mut self) {
            unsafe {
                if !self.0.is_null() {
                    ffi::sws_freeContext(self.0);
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

    fn classify_subtype(guid: GUID) -> Option<CamPixFmt> {
        if guid == MFVideoFormat_RGB24 {
            Some(CamPixFmt::Rgb24)
        } else if guid == MFVideoFormat_RGB32 {
            Some(CamPixFmt::Rgb32)
        } else if guid == MFVideoFormat_NV12 {
            Some(CamPixFmt::Nv12)
        } else if guid == MFVideoFormat_YUY2 {
            Some(CamPixFmt::Yuy2)
        } else if guid == MFVideoFormat_I420 || guid == MFVideoFormat_IYUV {
            Some(CamPixFmt::I420)
        } else if guid == MFVideoFormat_MJPG {
            Some(CamPixFmt::Mjpg)
        } else {
            None
        }
    }

    unsafe fn select_best_native_type(
        reader: &IMFSourceReader,
        target_w: u32,
        target_h: u32,
        target_fps: u32,
    ) {
        let mut best: Option<(i64, IMFMediaType)> = None;
        for idx in 0..256u32 {
            let Ok(mt) = (unsafe { reader.GetNativeMediaType(FIRST_VIDEO_STREAM, idx) }) else {
                break;
            };
            let Ok(size_u64) = (unsafe { mt.GetUINT64(&MF_MT_FRAME_SIZE) }) else {
                continue;
            };
            let (w, h) = unpack_u64(size_u64);
            if w == 0 || h == 0 || w > 3840 || h > 2160 {
                continue;
            }
            let subtype = unsafe { mt.GetGUID(&MF_MT_SUBTYPE) }.ok();
            let fmt_bonus: i64 = match subtype.and_then(classify_subtype) {
                Some(CamPixFmt::Nv12) | Some(CamPixFmt::I420) => 300,
                Some(CamPixFmt::Yuy2) => 220,
                Some(CamPixFmt::Mjpg) => 180,
                Some(CamPixFmt::Rgb24) | Some(CamPixFmt::Rgb32) => 260,
                None => -500,
            };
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

            let res_diff = (w as i64 - target_w as i64).abs() + (h as i64 - target_h as i64).abs();
            let over_penalty = if w > target_w || h > target_h { 1500 } else { 0 };
            let fps_bonus = (fps.min(target_fps) as i64) * 35;
            let score = fps_bonus + fmt_bonus - res_diff - over_penalty;

            if best.as_ref().map(|(s, _)| score > *s).unwrap_or(true) {
                best = Some((score, mt));
            }
        }
        if let Some((_, best_mt)) = best {
            let _ = unsafe { reader.SetCurrentMediaType(FIRST_VIDEO_STREAM, None, &best_mt) };
        }
    }

    fn default_stride_for(fmt: CamPixFmt, width: u32) -> i32 {
        match fmt {
            CamPixFmt::Rgb24 => (width * 3) as i32,
            CamPixFmt::Rgb32 => (width * 4) as i32,
            CamPixFmt::Yuy2 => (width * 2) as i32,
            CamPixFmt::Nv12 | CamPixFmt::I420 => width as i32,
            CamPixFmt::Mjpg => 0,
        }
    }

    fn create_sws_for_webcam(fmt: CamPixFmt, width: u32, height: u32) -> Option<SwsGuard> {
        let av_fmt = match fmt {
            CamPixFmt::Nv12 => ffi::AVPixelFormat::AV_PIX_FMT_NV12,
            CamPixFmt::Yuy2 => ffi::AVPixelFormat::AV_PIX_FMT_YUYV422,
            CamPixFmt::I420 => ffi::AVPixelFormat::AV_PIX_FMT_YUV420P,
            _ => return None,
        };
        let ctx = unsafe {
            ffi::sws_getContext(
                width as i32,
                height as i32,
                av_fmt,
                width as i32,
                height as i32,
                ffi::AVPixelFormat::AV_PIX_FMT_BGR24,
                1i32, // SWS_FAST_BILINEAR
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null(),
            )
        };
        if ctx.is_null() {
            None
        } else {
            Some(SwsGuard(ctx))
        }
    }

    fn convert_sample_to_bgr(
        slice: &[u8],
        fmt: CamPixFmt,
        width: u32,
        height: u32,
        stride: i32,
        sws: Option<&SwsGuard>,
    ) -> Option<Vec<u8>> {
        let w = width as usize;
        let h = height as usize;
        let row_bytes = w * 3;
        let frame_bytes = row_bytes * h;

        match fmt {
            CamPixFmt::Mjpg => {
                let mut dec = JpegDecoder::new(slice);
                let mut pixels = dec.decode().ok()?;
                if pixels.len() < frame_bytes {
                    return None;
                }
                for chunk in pixels[..frame_bytes].chunks_exact_mut(3) {
                    chunk.swap(0, 2);
                }
                let mut out = take_pooled_frame_buf(frame_bytes);
                out.copy_from_slice(&pixels[..frame_bytes]);
                Some(out)
            }
            CamPixFmt::Rgb24 => {
                let abs_stride = (stride.unsigned_abs() as usize).max(row_bytes);
                let bottom_up = stride < 0;
                let mut out = take_pooled_frame_buf(frame_bytes);
                if !bottom_up && abs_stride == row_bytes && slice.len() >= frame_bytes {
                    out.copy_from_slice(&slice[..frame_bytes]);
                } else {
                    for y in 0..h {
                        let sy = if bottom_up { h - 1 - y } else { y };
                        let s_off = sy * abs_stride;
                        let d_off = y * row_bytes;
                        if s_off + row_bytes <= slice.len() {
                            out[d_off..d_off + row_bytes]
                                .copy_from_slice(&slice[s_off..s_off + row_bytes]);
                        }
                    }
                }
                Some(out)
            }
            CamPixFmt::Rgb32 => {
                // Windows MFVideoFormat_RGB32 is 4-byte BGRA (B, G, R, X)
                let abs_stride = (stride.unsigned_abs() as usize).max(w * 4);
                let bottom_up = stride < 0;
                let mut out = take_pooled_frame_buf(frame_bytes);
                for y in 0..h {
                    let sy = if bottom_up { h - 1 - y } else { y };
                    let s_off = sy * abs_stride;
                    let d_off = y * row_bytes;
                    if s_off + w * 4 <= slice.len() {
                        let s_row = &slice[s_off..s_off + w * 4];
                        let d_row = &mut out[d_off..d_off + row_bytes];
                        for (dst, src) in d_row.chunks_exact_mut(3).zip(s_row.chunks_exact(4)) {
                            dst[0] = src[0];
                            dst[1] = src[1];
                            dst[2] = src[2];
                        }
                    }
                }
                Some(out)
            }
            CamPixFmt::Nv12 => {
                let sws = sws?;
                let y_stride = (stride.unsigned_abs() as usize).max(w);
                let uv_off = y_stride * h;
                if slice.len() < uv_off + y_stride * (h / 2) {
                    return None;
                }
                let mut out = take_pooled_frame_buf(frame_bytes);
                let src_ptrs = [
                    slice.as_ptr(),
                    unsafe { slice.as_ptr().add(uv_off) },
                    ptr::null(),
                    ptr::null(),
                ];
                let src_strides = [y_stride as i32, y_stride as i32, 0, 0];
                let dst_ptrs = [out.as_mut_ptr(), ptr::null_mut(), ptr::null_mut(), ptr::null_mut()];
                let dst_strides = [row_bytes as i32, 0, 0, 0];
                unsafe {
                    ffi::sws_scale(
                        sws.0,
                        src_ptrs.as_ptr(),
                        src_strides.as_ptr(),
                        0,
                        height as i32,
                        dst_ptrs.as_ptr(),
                        dst_strides.as_ptr(),
                    );
                }
                Some(out)
            }
            CamPixFmt::Yuy2 => {
                let sws = sws?;
                let y_stride = (stride.unsigned_abs() as usize).max(w * 2);
                if slice.len() < y_stride * h {
                    return None;
                }
                let mut out = take_pooled_frame_buf(frame_bytes);
                let src_ptrs = [slice.as_ptr(), ptr::null(), ptr::null(), ptr::null()];
                let src_strides = [y_stride as i32, 0, 0, 0];
                let dst_ptrs = [out.as_mut_ptr(), ptr::null_mut(), ptr::null_mut(), ptr::null_mut()];
                let dst_strides = [row_bytes as i32, 0, 0, 0];
                unsafe {
                    ffi::sws_scale(
                        sws.0,
                        src_ptrs.as_ptr(),
                        src_strides.as_ptr(),
                        0,
                        height as i32,
                        dst_ptrs.as_ptr(),
                        dst_strides.as_ptr(),
                    );
                }
                Some(out)
            }
            CamPixFmt::I420 => {
                let sws = sws?;
                let y_stride = (stride.unsigned_abs() as usize).max(w);
                let uv_stride = y_stride / 2;
                let u_off = y_stride * h;
                let v_off = u_off + uv_stride * (h / 2);
                if slice.len() < v_off + uv_stride * (h / 2) {
                    return None;
                }
                let mut out = take_pooled_frame_buf(frame_bytes);
                let src_ptrs = [
                    slice.as_ptr(),
                    unsafe { slice.as_ptr().add(u_off) },
                    unsafe { slice.as_ptr().add(v_off) },
                    ptr::null(),
                ];
                let src_strides = [y_stride as i32, uv_stride as i32, uv_stride as i32, 0];
                let dst_ptrs = [out.as_mut_ptr(), ptr::null_mut(), ptr::null_mut(), ptr::null_mut()];
                let dst_strides = [row_bytes as i32, 0, 0, 0];
                unsafe {
                    ffi::sws_scale(
                        sws.0,
                        src_ptrs.as_ptr(),
                        src_strides.as_ptr(),
                        0,
                        height as i32,
                        dst_ptrs.as_ptr(),
                        dst_strides.as_ptr(),
                    );
                }
                Some(out)
            }
        }
    }

    pub fn run_webcam_impl(app: AppHandle, spec: String, session_id: u64) {
        let _ = ff::init();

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

        let (source, reader, width, height, stride, pix_fmt) = unsafe {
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

            // Check if current native subtype is ALREADY directly supported by our fast converter (NV12/YUY2/I420/MJPG/RGB).
            // Only ask Media Foundation MFT to convert if the native format is unknown!
            let cur_sub = reader
                .GetCurrentMediaType(FIRST_VIDEO_STREAM)
                .ok()
                .and_then(|m| m.GetGUID(&MF_MT_SUBTYPE).ok())
                .and_then(classify_subtype);

            if cur_sub.is_none() {
                for target_guid in [MFVideoFormat_NV12, MFVideoFormat_RGB32, MFVideoFormat_RGB24] {
                    if let Ok(mt) = MFCreateMediaType() {
                        let _ = mt.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video);
                        let _ = mt.SetGUID(&MF_MT_SUBTYPE, &target_guid);
                        if reader.SetCurrentMediaType(FIRST_VIDEO_STREAM, None, &mt).is_ok() {
                            break;
                        }
                    }
                }
            }

            let cur_mt = match reader.GetCurrentMediaType(FIRST_VIDEO_STREAM) {
                Ok(m) => m,
                Err(e) => {
                    let _ = source.Shutdown();
                    emit_err(
                        &app,
                        session_id,
                        format!("Формат камеры не поддерживается: {e}"),
                    );
                    return;
                }
            };

            let (w, h) = cur_mt
                .GetUINT64(&MF_MT_FRAME_SIZE)
                .map(unpack_u64)
                .unwrap_or((1280, 720));
            let active_guid = cur_mt.GetGUID(&MF_MT_SUBTYPE).unwrap_or(MFVideoFormat_NV12);
            let pix_fmt = classify_subtype(active_guid).unwrap_or(CamPixFmt::Nv12);
            let stride = cur_mt
                .GetUINT32(&MF_MT_DEFAULT_STRIDE)
                .map(|v| v as i32)
                .unwrap_or_else(|_| default_stride_for(pix_fmt, w));

            (source, reader, w, h, stride, pix_fmt)
        };

        let sws = create_sws_for_webcam(pix_fmt, width, height);
        push_pc_log(format!(
            "WEBCAM START session=#{session_id} name=\"{chosen_name}\" {width}x{height} fmt={pix_fmt:?} stride={stride}"
        ));
        set_stream_connected(true);

        let ui_tx = spawn_ui_encoder(app.clone());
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
                    FIRST_VIDEO_STREAM,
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
                    let res = convert_sample_to_bgr(slice, pix_fmt, width, height, stride, sws.as_ref());
                    let _ = buf.Unlock();
                    res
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
                        decoder: format!("Webcam {:?}", pix_fmt),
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

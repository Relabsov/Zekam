<div align="center">

<img src="docs/banner-en.png" alt="Zekam — Android to PC 1080p 60 FPS Webcam" width="100%" />

# Zekam

**Turn any Android smartphone into an ultra-smooth 1080p 60 FPS webcam for Discord, OBS, Telegram & Zoom.**

*Free • Open-Source • No Watermarks • Expressive Material You • Built with Rust + Tauri & Jetpack Compose*

[![Website](https://img.shields.io/badge/Website-zekam.relabsov.ru-B7F397?style=for-the-badge&logo=googlechrome&logoColor=0F3004&labelColor=171F15)](https://zekam.relabsov.ru)
[![Latest Release](https://img.shields.io/github/v/release/Relabsov/Zekam?style=for-the-badge&color=B7F397&labelColor=171F15)](https://github.com/Relabsov/Zekam/releases/latest)
[![License](https://img.shields.io/badge/License-MIT-A2E8D6?style=for-the-badge&labelColor=171F15)](LICENSE)
[![Platform](https://img.shields.io/badge/Windows_10/11_|_Android_8+-284B1D?style=for-the-badge&labelColor=171F15)](#download)

**English** · [Русский (README.ru.md)](README.ru.md) · [Changelog](https://zekam.relabsov.ru/changelog)

</div>

---

## Why Zekam?

Most phone-to-webcam apps lock **1080p 60 FPS** behind paid subscriptions, slap watermarks over your video, or burn 15–25% CPU while you play games. **Zekam** was engineered from the ground up to deliver crisp 11 Mbps H.264 High Profile video with minimal PC overhead, real-time AI background matting, and native Discord integration — **100% free and open-source**.

| Feature | **Zekam** | DroidCam (Free) | Iriun (Free) | Camo (Free) |
| :--- | :---: | :---: | :---: | :---: |
| **1080p @ 60 FPS** | Free | Paid | 30 FPS / Paid | Paid |
| **No Watermarks** | Yes | Yes (480p) | Watermark | Watermark |
| **Multi-Lens (`0.6× / 1× / 2× / 3×`)** | Yes | Paid | No | Paid |
| **AI Background Blur & Image (RVM 16:9)** | Built-in | No | Paid | Paid |
| **Photoshop-style Free Transform Overlays** | Built-in | No | No | No |
| **Discord 1080p60 + Soundboard FX + Call Bar** | Built-in | No | No | No |
| **Idle / Tray CPU Usage** | **~0.08% CPU** | ~2–5% | ~3–6% | ~4–8% |
| **1-Click Auto-Updates (PC + Android)** | Yes | Manual | Manual | Yes |
| **Open-Source** | **MIT** | Closed | Closed | Closed |

---

## Key Features

### Camera & Streaming Engine
- **True 1080p 60 FPS** over **USB (~35 ms latency)** and **Wi-Fi** (LAN auto-discovery + Android `WIFI_MODE_FULL_LOW_LATENCY` lock + dedicated 40-frame queue).
- **Multi-Lens Control from PC:** Switch between ultrawide (`0.6×`), main (`1×`), portrait (`2×`), telephoto (`3×`), and front camera, plus smooth zoom, flashlight, and exposure.
- **Screen-Off Background Mode:** Keeps streaming at 60 FPS with your phone screen locked or in OLED blackout mode.
- **Tested Devices & Open Testing:** Currently verified only on **OnePlus 12** and **Xiaomi 14T** (Android 8–16 supported in architecture — we welcome community reports to expand the verified devices list!).

### Built-in AI Studio
- **Robust Video Matting (RVM 16:9):** Clean, flicker-free neural background separation without a green screen.
- **DSLR Background Blur & Custom Backgrounds:** Adjust bokeh strength or place any image behind you.
- **Free Transform Editor:** Drag, resize, and stretch background images, foreground stickers, and Soundboard memes directly over the live preview.
- **Presets & Color Controls:** Mirror, 90° rotate, B&W cinema mode, instant freeze-frame (`F`), and animated Material You standby screen when disconnected.

### Discord Integration (`ZekamDiscord` BetterDiscord Plugin)
- Installs in **1 click** directly from Zekam Settings (`⚙`).
- **1080p 60 FPS Discord Calls:** Unlocks higher webcam capture quality & bitrate.
- **14 Soundboard FX Animations:** Bind images/memes to Discord Soundboard sounds — they pop in over or behind you and smoothly fade out at 60 FPS without lag.
- **Discord Voice Call Bar Controls:** Native green Zekam pill right inside Discord's bottom call bar for 1-click Freeze, Blur, Zoom, Flashlight, and meme triggers.

### Ultra-Light Rust Desktop Engine
- Built with **Rust + Tauri v2 + D3D11VA hardware H.264 decoding**.
- **Focus-Aware Preview Throttling:** 24 FPS focused → 2 FPS behind games/Discord → 0 FPS in tray, while Virtual Cam stays locked at **1080p 60 FPS**.
- **Zero-Allocation 6 MB Buffer Pool** + lazy-loaded ONNX Runtime with thread spinning disabled (`~0.08% idle CPU`, `~6 MB Working Set` in tray).
- **RU / EN Interface** on Windows, Android, and website with automatic language detection.

---

## Download

Grab the latest installers from [**GitHub Releases**](https://github.com/Relabsov/Zekam/releases/latest) or [**zekam.relabsov.ru**](https://zekam.relabsov.ru/#download):

- **`Zekam-Setup.exe`** — Full Windows 10/11 installer (includes virtual camera driver, ADB, ONNX Runtime, RVM model & BetterDiscord plugin).
- **`Zekam.apk`** — Signed Android 8.0+ Release APK.
- **`Zekam-Debug.apk`** — Side-by-side diagnostics APK for inspecting codecs, lenses & FPS on any device.
- **`ZekamDiscord.plugin.js`** — Standalone BetterDiscord plugin (also auto-installed from Zekam settings).

---

## Quick Start

1. **Android:** Install `Zekam.apk`, grant Camera permission, and tap **Start**. *(For USB mode, enable USB Debugging in Developer Options.)*
2. **Windows:** Run `Zekam-Setup.exe`, open **Zekam**, choose **USB** (click `↻` and select your phone) or **Wi-Fi** (auto-discovered), and click **Connect**.
3. **Discord / OBS / Telegram:** Click **Start Virtual Cam** in the bottom dock and choose **Zekam** as your webcam.

---

## Project Structure

```text
Zekam/
├── pc-client/        # Windows Tauri v2 + Rust (FFmpeg H.264, DirectShow softcam, ONNX RVM) + React/Vite UI
├── android-app/      # Android Camera2 + MediaCodec H.264 + Ktor CIO HTTP Server + Jetpack Compose UI
├── discord-plugin/   # Unified BetterDiscord plugin (1080p60 + Soundboard FX + Discord call bar UI)
├── installer/        # Inno Setup Windows installer script
├── website/          # Official Material 3 Expressive website (zekam.relabsov.ru)
└── docs/             # Visual assets & banners
```

---

## Building from Source

### Windows Client (`pc-client/`)
Requirements: Rust toolchain (MSVC x64), Node.js 20+, FFmpeg dev SDK, and `softcam.lib` / `onnxruntime.dll`.
```bash
cd pc-client
npm install
npm run build
cd src-tauri
cargo build --release --features tauri/custom-protocol
```

### Android App (`android-app/`)
Requirements: JDK 17+, Android SDK.
```bash
cd android-app
./gradlew assembleRelease
```
*(Optional signing env vars: `ZEKAM_KEYSTORE_PATH`, `ZEKAM_KEYSTORE_PASSWORD`, `ZEKAM_KEY_ALIAS`, `ZEKAM_KEY_PASSWORD`.)*

---

## Transparency & Tested Devices

- **Built with AI:** To be completely transparent, the entire **Zekam** project (Windows client, Android app, BetterDiscord plugin, installer, and website) was created with the help of **Gemini Neon (Antigravity)**.
- **Currently Tested Devices:** At this stage, Zekam has been real-world tested **only on OnePlus 12 and Xiaomi 14T**.
- **Help Us Expand Device Support:** We are open to expanding the list of verified devices! If you try Zekam on another smartphone, please let us know how it runs (or share a log from `Zekam-Debug.apk` if any lens/FPS quirk pops up) via [**GitHub Issues**](https://github.com/Relabsov/Zekam/issues) or [**zekam.relabsov.ru/#report**](https://zekam.relabsov.ru/#report).

---

## Feedback & Bug Reports

Found a bug or want to suggest a feature? Use the built-in feedback form on [**zekam.relabsov.ru/#report**](https://zekam.relabsov.ru/#report) or open a [**GitHub Issue**](https://github.com/Relabsov/Zekam/issues).

## License

Released under the [MIT License](LICENSE). Created by **Relabsov**.

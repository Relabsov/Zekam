/**
 * @name ZekamDiscord
 * @author Relabsov
 * @description Единый плагин Zekam для Discord: FullHD 1080p 60 FPS для веб-камеры, аудиоэмодзи Soundboard → Zekam и быстрая зелёная панель управления камерой прямо в баре звонка Discord.
 * @version 2.1.0
 */

const DEFAULTS = Object.freeze({
    // Camera 1080p 60 FPS settings
    enabled: true,
    resolution: "1920x1080",
    fps: 60,
    codec: "auto",
    maxBitrateKbps: 6000,
    adaptiveBitrate: true,
    minBitrateKbps: 750,
    // Soundboard FX & Call Bar UI settings
    soundFxEnabled: true,
    showCallControls: true,
    onlyMyClicks: false,
    showSoundToast: false,
    endpoint: "http://127.0.0.1:47891/trigger"
});

const ZEKAM_BASE_URL = "http://127.0.0.1:47891";

const ZEKAM_CALL_BAR_CSS = `
.zekam-call-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 48px;
    padding: 0 6px;
    margin: 0 4px;
    border-radius: 14px;
    background: #141a12;
    border: 1px solid rgba(183, 243, 151, 0.22);
    box-shadow: 0 4px 16px rgba(0, 0, 0, 0.35);
    box-sizing: border-box;
    flex-shrink: 0;
    z-index: 5;
}
.zekam-bar-btn {
    width: 36px;
    height: 36px;
    border-radius: 10px;
    border: none;
    background: transparent;
    color: #d6e4cf;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition: background 0.14s ease, color 0.14s ease, transform 0.1s ease;
    padding: 0;
    font-size: 16px;
}
.zekam-bar-btn:hover {
    background: rgba(183, 243, 151, 0.14);
    color: #ffffff;
}
.zekam-bar-btn:active {
    transform: scale(0.93);
}
.zekam-bar-btn.zk-active-mint {
    background: #b7f397 !important;
    color: #0e2d04 !important;
}
.zekam-bar-btn.zk-active-amber {
    background: #ffdf9e !important;
    color: #3e2e00 !important;
}
.zekam-popover {
    position: fixed;
    width: 308px;
    padding: 14px;
    border-radius: 22px;
    background: #151b13;
    border: 1px solid rgba(183, 243, 151, 0.22);
    box-shadow: 0 18px 48px rgba(0, 0, 0, 0.65);
    color: #ecf2e8;
    font-family: "gg sans", "Noto Sans", system-ui, sans-serif;
    z-index: 99999;
    user-select: none;
    animation: zekamPopIn 0.14s ease-out;
}
@keyframes zekamPopIn {
    from { opacity: 0; transform: translateY(8px) scale(0.97); }
    to { opacity: 1; transform: translateY(0) scale(1); }
}
.zekam-pop-hdr {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: 12px;
}
.zekam-pop-brand {
    display: flex;
    align-items: center;
    gap: 8px;
}
.zekam-pop-title {
    font-size: 14px;
    font-weight: 700;
    color: #ecf2e8;
    line-height: 1.1;
}
.zekam-pop-sub {
    font-size: 11px;
    color: #93a08d;
    display: flex;
    align-items: center;
    gap: 5px;
    margin-top: 2px;
}
.zekam-dot {
    width: 7px;
    height: 7px;
    border-radius: 99px;
    background: #5b6657;
    display: inline-block;
}
.zekam-dot.live { background: #b7f397; box-shadow: 0 0 8px rgba(183,243,151,0.65); }
.zekam-open-btn {
    padding: 5px 10px;
    border-radius: 99px;
    border: none;
    background: #243120;
    color: #b7f397;
    font-size: 11px;
    font-weight: 700;
    cursor: pointer;
}
.zekam-open-btn:hover { filter: brightness(1.15); }
.zekam-sec-lbl {
    font-size: 11px;
    font-weight: 600;
    color: #93a08d;
    margin: 10px 0 6px;
    display: flex;
    justify-content: space-between;
}
.zekam-seg {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 5px;
    padding: 3px;
    border-radius: 14px;
    background: #10140f;
}
.zekam-seg button {
    padding: 7px 6px;
    border: none;
    border-radius: 11px;
    background: transparent;
    color: #b8c4b2;
    font-size: 11px;
    font-weight: 700;
    cursor: pointer;
    transition: all 0.12s ease;
}
.zekam-seg button:hover { color: #fff; }
.zekam-seg button.active {
    background: #b7f397;
    color: #0e2d04;
}
.zekam-grid {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 6px;
}
.zekam-tile {
    padding: 8px 6px;
    border: none;
    border-radius: 13px;
    background: #212a1e;
    color: #dce6d7;
    font-size: 11px;
    font-weight: 700;
    cursor: pointer;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 3px;
    transition: all 0.12s ease;
}
.zekam-tile:hover { background: #2c3828; }
.zekam-tile.active { background: #b7f397; color: #0e2d04; }
.zekam-tile.amber { background: #ffdf9e; color: #3e2e00; }
.zekam-lens-row {
    display: flex;
    align-items: center;
    gap: 5px;
}
.zekam-lens-btn {
    padding: 5px 8px;
    border-radius: 99px;
    border: none;
    background: #212a1e;
    color: #dce6d7;
    font-size: 11px;
    font-weight: 700;
    cursor: pointer;
}
.zekam-lens-btn:hover { background: #2f3e2a; color: #b7f397; }
.zekam-range {
    width: 100%;
    accent-color: #b7f397;
    cursor: pointer;
    margin-top: 4px;
}
.zekam-triggers {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
    max-height: 76px;
    overflow-y: auto;
}
.zekam-tr-chip {
    padding: 5px 10px;
    border-radius: 99px;
    border: none;
    background: #273921;
    color: #d8fac2;
    font-size: 11px;
    font-weight: 700;
    cursor: pointer;
}
.zekam-tr-chip:hover { background: #b7f397; color: #0e2d04; }
.zekam-offline {
    padding: 12px;
    border-radius: 14px;
    background: #1d241b;
    color: #a9b6a3;
    font-size: 12px;
    line-height: 1.4;
    text-align: center;
}
`;

const ZEKAM_LOGO_SVG = `<svg viewBox="0 0 108 108" width="22" height="22" fill="none"><rect x="4" y="4" width="100" height="100" rx="30" fill="#171E14"/><circle cx="54" cy="54" r="36" fill="#222D1E"/><circle cx="54" cy="54" r="31" fill="#131911"/><path d="M31.9 65.1 A25 25 0 0 1 70.9 35.6" stroke="#D8FAC2" stroke-width="8" stroke-linecap="round"/><path d="M76.1 42.9 A25 25 0 0 1 37.1 72.4" stroke="#7AD459" stroke-width="8" stroke-linecap="round"/><circle cx="54" cy="54" r="13.8" fill="#10150E"/><circle cx="54" cy="54" r="9.4" fill="#B7F397"/><circle cx="50.3" cy="50.5" r="2.8" fill="#FFFFFF"/></svg>`;

const PRIMARY_VIDEO_CODECS = new Set([
    "video/rtx",
    "video/red",
    "video/ulpfec",
    "video/flexfec-03"
]);

const clamp = (value, minimum, maximum) => Math.min(maximum, Math.max(minimum, value));
const asNumber = (value, fallback) => {
    const number = Number(value);
    return Number.isFinite(number) ? number : fallback;
};

module.exports = class ZekamDiscord {
    constructor(meta) {
        this.meta = meta || { name: "ZekamDiscord" };
        this.api = new BdApi(this.meta.name);
        const stored = this.api.Data.load("settings") || {};
        this.settings = this._sanitizeSettings({ ...DEFAULTS, ...stored });
        this.running = false;

        // Camera 1080p 60 FPS state
        this.cameraTracks = new Set();
        this.cameraTrackLookup = new WeakSet();
        this.peers = new Set();
        this.senderPeers = new WeakMap();
        this.senderBaselines = new WeakMap();
        this.appliedSenders = new Set();
        this.codecSelections = new WeakMap();
        this.adaptiveBitrates = new WeakMap();
        this.previousStats = new WeakMap();
        this.peerListeners = new Map();
        this.restorePatches = [];
        this.nativeConnections = new Set();
        this.nativeConnectionUpdating = new WeakSet();
        this.adaptiveTimer = null;
        this.adaptiveBusy = false;

        // Soundboard FX state
        this.dispatcher = null;
        this.soundboardStore = null;
        this.userStore = null;
        this.voiceStateStore = null;
        this.lastDomBySound = new Map();
        this.lastFluxByKey = new Map();

        // Discord Voice Call Bar UI state
        this.domObserver = null;
        this.injectTimer = null;
        this.statusTimer = null;
        this.popoverEl = null;
        this.pillEl = null;
        this.zekamOnline = false;
        this.zekamState = {
            connected: false,
            vcam: false,
            frozen: false,
            flipH: false,
            bw: false,
            bgMode: "none",
            blurStrength: 55,
            hasBgImage: false,
            fgEnabled: false,
            hasFgImage: false,
            flashOn: false,
            zoomVal: 1.0,
            triggers: []
        };

        this._onFluxEffect = this._onFluxEffect.bind(this);
        this._onDomClick = this._onDomClick.bind(this);
        this._onDocClickClosePopover = this._onDocClickClosePopover.bind(this);
        this._onKeyDown = this._onKeyDown.bind(this);
    }

    start() {
        const stored = this.api.Data.load("settings") || {};
        this.settings = this._sanitizeSettings({ ...DEFAULTS, ...stored });
        this.running = true;

        // 1. Camera 1080p 60 FPS hooks
        this._installBrowserPatches();
        this._installNativeQualityPatches();
        this._startAdaptiveLoop();

        // 2. Soundboard -> Zekam FX hooks
        const wp = this.api.Webpack;
        if (wp) {
            this.dispatcher = wp.getModule(m => m && typeof m.subscribe === "function" && typeof m.dispatch === "function", { searchExports: true });
            this.soundboardStore = wp.getStore("SoundboardStore");
            this.userStore = wp.getStore("UserStore");
            this.voiceStateStore = wp.getStore("VoiceStateStore");
            if (this.dispatcher) {
                this.dispatcher.subscribe("VOICE_CHANNEL_EFFECT_SEND", this._onFluxEffect);
            }
        }
        document.addEventListener("click", this._onDomClick, true);

        // 3. Voice Call Bar Zekam Controls injection
        try { this.api.DOM.addStyle(ZEKAM_CALL_BAR_CSS); } catch (_) {
            try { BdApi.DOM.addStyle("ZekamDiscordStyles", ZEKAM_CALL_BAR_CSS); } catch (_) {}
        }
        document.addEventListener("mousedown", this._onDocClickClosePopover, true);
        document.addEventListener("keydown", this._onKeyDown, true);
        this._startCallBarObserver();

        this._toast("ZekamDiscord активен: 1080p 60 FPS + Soundboard FX + панель в звонке!", "success", 5000);
    }

    stop() {
        this.running = false;
        if (this.adaptiveTimer) clearInterval(this.adaptiveTimer);
        this.adaptiveTimer = null;

        this._stopCallBarObserver();
        this._removeCallBarUI();
        try { this.api.DOM.removeStyle(); } catch (_) {}
        try { BdApi.DOM.removeStyle("ZekamDiscordStyles"); } catch (_) {}
        document.removeEventListener("mousedown", this._onDocClickClosePopover, true);
        document.removeEventListener("keydown", this._onKeyDown, true);

        if (this.dispatcher) {
            try { this.dispatcher.unsubscribe("VOICE_CHANNEL_EFFECT_SEND", this._onFluxEffect); } catch (_) {}
        }
        document.removeEventListener("click", this._onDomClick, true);

        for (const sender of this.appliedSenders) this._restoreSender(sender);
        this.appliedSenders.clear();

        for (const [peer, listener] of this.peerListeners) {
            try { peer.removeEventListener("connectionstatechange", listener); } catch (_) {}
        }
        this.peerListeners.clear();
        this.peers.clear();
        this.nativeConnections.clear();
        this.cameraTracks.clear();

        try { this.api.Patcher.unpatchAll(); } catch (_) {}
        for (const restore of this.restorePatches.reverse()) restore();
        this.restorePatches = [];
    }

    getSettingsPanel() {
        const codecOptions = this._getCodecOptions();
        if (!codecOptions.some(option => option.value === this.settings.codec)) {
            codecOptions.push({
                label: `${this.settings.codec} (не найден в WebRTC)`,
                value: this.settings.codec
            });
        }

        return this.api.UI.buildSettingsPanel({
            settings: [
                {
                    type: "category",
                    id: "soundfx",
                    name: "Аудиоэмодзи Soundboard → Zekam",
                    collapsible: true,
                    shown: true,
                    settings: [
                        {
                            type: "switch",
                            id: "showCallControls",
                            name: "Показывать кнопки управления Zekam в баре звонка",
                            note: "Добавляет зелёную панель Zekam (стоп-кадр, размытие, фон, вспышка, зум и мемы) прямо рядом с Soundboard.",
                            value: this.settings.showCallControls
                        },
                        {
                            type: "switch",
                            id: "soundFxEnabled",
                            name: "Отправлять звуки Soundboard в Zekam",
                            note: "При нажатии аудиоэмодзи Zekam покажет привязанную картинку с выбранной анимацией.",
                            value: this.settings.soundFxEnabled
                        },
                        {
                            type: "switch",
                            id: "onlyMyClicks",
                            name: "Только мои нажатия",
                            note: "Если выключено — срабатывает, когда бибикает кто угодно в твоём голосовом канале.",
                            value: this.settings.onlyMyClicks
                        },
                        {
                            type: "switch",
                            id: "showSoundToast",
                            name: "Показывать уведомление с именем звука",
                            note: "Полезно, чтобы увидеть точное имя аудиоэмодзи.",
                            value: this.settings.showSoundToast
                        }
                    ]
                },
                {
                    type: "category",
                    id: "capture",
                    name: "Камера 1080p 60 FPS",
                    collapsible: true,
                    shown: true,
                    settings: [
                        {
                            type: "switch",
                            id: "enabled",
                            name: "Включить высокое качество камеры",
                            note: "Запрашивает FullHD 60 FPS у Discord и отключает урезание кадров.",
                            value: this.settings.enabled
                        },
                        {
                            type: "dropdown",
                            id: "resolution",
                            name: "Разрешение захвата",
                            note: "Рекомендуется 1920 × 1080 для Zekam.",
                            value: this.settings.resolution,
                            options: [
                                { label: "1280 × 720", value: "1280x720" },
                                { label: "1920 × 1080", value: "1920x1080" },
                                { label: "2560 × 1440", value: "2560x1440" },
                                { label: "3840 × 2160", value: "3840x2160" }
                            ]
                        },
                        {
                            type: "dropdown",
                            id: "fps",
                            name: "Частота кадров (FPS)",
                            note: "60 FPS по умолчанию.",
                            value: this.settings.fps,
                            options: [
                                { label: "30 FPS", value: 30 },
                                { label: "60 FPS", value: 60 },
                                { label: "90 FPS", value: 90 },
                                { label: "120 FPS", value: 120 }
                            ]
                        }
                    ]
                },
                {
                    type: "category",
                    id: "bitrate",
                    name: "Битрейт и кодек",
                    collapsible: true,
                    shown: false,
                    settings: [
                        {
                            type: "dropdown",
                            id: "codec",
                            name: "Предпочитаемый видеокодек",
                            note: "По умолчанию автоматически.",
                            value: this.settings.codec,
                            options: codecOptions
                        },
                        {
                            type: "number",
                            id: "maxBitrateKbps",
                            name: "Максимальный битрейт (kbps)",
                            note: "6000 kbps оптимально для 1080p 60 FPS.",
                            value: this.settings.maxBitrateKbps,
                            min: 100,
                            max: 50000,
                            step: 100
                        },
                        {
                            type: "switch",
                            id: "adaptiveBitrate",
                            name: "Адаптивный битрейт",
                            note: "Снижает битрейт при потерях пакетов и возвращает обратно.",
                            value: this.settings.adaptiveBitrate
                        },
                        {
                            type: "number",
                            id: "minBitrateKbps",
                            name: "Минимальный порог битрейта (kbps)",
                            note: "Нижний предел при плохой сети.",
                            value: this.settings.minBitrateKbps,
                            min: 50,
                            max: 50000,
                            step: 50,
                            enableWith: "adaptiveBitrate"
                        }
                    ]
                }
            ],
            onChange: (_, id, value) => this._updateSetting(id, value)
        });
    }

    _sanitizeSettings(settings) {
        const resolution = /^\d+x\d+$/.test(String(settings.resolution))
            ? String(settings.resolution)
            : DEFAULTS.resolution;
        const maxBitrateKbps = clamp(Math.round(asNumber(settings.maxBitrateKbps, DEFAULTS.maxBitrateKbps)), 100, 50000);
        const minBitrateKbps = clamp(
            Math.round(asNumber(settings.minBitrateKbps, DEFAULTS.minBitrateKbps)),
            50,
            maxBitrateKbps
        );

        return {
            enabled: Boolean(settings.enabled),
            resolution,
            fps: clamp(Math.round(asNumber(settings.fps, DEFAULTS.fps)), 1, 240),
            codec: String(settings.codec || "auto").toLowerCase(),
            maxBitrateKbps,
            adaptiveBitrate: Boolean(settings.adaptiveBitrate),
            minBitrateKbps,
            soundFxEnabled: settings.soundFxEnabled !== false,
            showCallControls: settings.showCallControls !== false,
            onlyMyClicks: Boolean(settings.onlyMyClicks),
            showSoundToast: Boolean(settings.showSoundToast),
            endpoint: typeof settings.endpoint === "string" && settings.endpoint.startsWith("http")
                ? settings.endpoint
                : DEFAULTS.endpoint
        };
    }

    _updateSetting(id, value) {
        const next = this._sanitizeSettings({ ...this.settings, [id]: value });
        const changed = this.settings[id] !== next[id];
        this.settings = next;
        this.api.Data.save("settings", this.settings);

        if (!changed) return;
        if (id === "showCallControls") {
            if (this.settings.showCallControls) this._tryInjectCallBar();
            else this._removeCallBarUI();
            return;
        }
        if (id === "soundFxEnabled" || id === "onlyMyClicks" || id === "showSoundToast") return;

        if (!this.settings.enabled) {
            for (const sender of this.appliedSenders) this._restoreSender(sender);
            return;
        }

        this._refreshActiveCameraSenders(id === "codec");
        this._refreshNativeConnections();
        if (id === "resolution" || id === "fps" || id === "codec") {
            this._toast("Перезапусти камеру в звонке, чтобы применить разрешение/FPS.", "info", 4500);
        }
    }

    // ==================== SOUNDBOARD -> ZEKAM FX ====================

    _resolveSoundName(event) {
        if (!event) return "";
        if (typeof event.soundName === "string" && event.soundName.trim()) return event.soundName.trim();
        if (event.sound && typeof event.sound.name === "string") return event.sound.name.trim();

        const soundId = event.soundId || (event.sound && event.sound.soundId);
        if (soundId && this.soundboardStore) {
            try {
                if (typeof this.soundboardStore.getSoundById === "function") {
                    const s = this.soundboardStore.getSoundById(soundId);
                    if (s && s.name) return String(s.name).trim();
                }
                if (typeof this.soundboardStore.getSounds === "function") {
                    const map = this.soundboardStore.getSounds();
                    if (map && typeof map.values === "function") {
                        for (const list of map.values()) {
                            if (!Array.isArray(list)) continue;
                            const found = list.find(x => String(x.soundId) === String(soundId));
                            if (found && found.name) return String(found.name).trim();
                        }
                    }
                }
            } catch (_) {}
        }
        return "";
    }

    _onFluxEffect(event) {
        if (!this.running || !this.settings.soundFxEnabled || !event) return;
        const soundId = event.soundId || (event.sound && event.sound.soundId);
        if (!soundId && !event.soundName) return;

        const me = this.userStore && typeof this.userStore.getCurrentUser === "function"
            ? this.userStore.getCurrentUser()
            : null;
        const isMe = Boolean(me && event.userId && String(event.userId) === String(me.id));
        if (this.settings.onlyMyClicks && !isMe) return;

        if (me && event.channelId && this.voiceStateStore && typeof this.voiceStateStore.getVoiceStateForUser === "function") {
            const myVs = this.voiceStateStore.getVoiceStateForUser(me.id);
            if (myVs && myVs.channelId && String(myVs.channelId) !== String(event.channelId)) return;
        }

        const name = this._resolveSoundName(event);
        if (!name) return;

        const now = Date.now();
        const key = name.toLowerCase();

        if (isMe) {
            const lastDom = this.lastDomBySound.get(key) || 0;
            if (now - lastDom < 1800) return;
        }

        const fluxKey = `${event.userId || "u"}:${key}`;
        const lastFlux = this.lastFluxByKey.get(fluxKey) || 0;
        if (now - lastFlux < 300) return;
        this.lastFluxByKey.set(fluxKey, now);

        this._fireZekam(name);
    }

    _onDomClick(e) {
        if (!this.running || !this.settings.soundFxEnabled) return;
        const btn = e.target && e.target.closest
            ? e.target.closest('button[class*="soundButton"], div[class*="soundButton"]')
            : null;
        if (!btn) return;

        const nameEl = btn.querySelector('[class*="soundName"]');
        const raw = (nameEl && nameEl.innerText) || btn.innerText || btn.getAttribute("aria-label") || "";
        const name = raw.trim().split(/\r?\n/).map(s => s.trim()).filter(Boolean).pop() || "";
        if (!name || name.length > 48 || name.toLowerCase().includes("добавить звук")) return;

        const now = Date.now();
        const key = name.toLowerCase();
        const prev = this.lastDomBySound.get(key) || 0;
        if (now - prev < 120) return;
        this.lastDomBySound.set(key, now);

        this._fireZekam(name);
    }

    _fireZekam(soundName) {
        const url = `${this.settings.endpoint}?sound=${encodeURIComponent(soundName)}`;
        fetch(url, { method: "GET", mode: "cors" }).catch(() => {});
        if (this.settings.showSoundToast) {
            this._toast(`Zekam FX: ${soundName}`, "info", 1800);
        }
    }

    // ==================== DISCORD VOICE CALL BAR ZEKAM CONTROLS ====================

    _startCallBarObserver() {
        this._tryInjectCallBar();
        if (this.domObserver) this.domObserver.disconnect();
        this.domObserver = new MutationObserver(() => {
            if (!this.running || !this.settings.showCallControls) return;
            if (this.pillEl && document.contains(this.pillEl)) return;
            if (this.injectTimer) return;
            this.injectTimer = setTimeout(() => {
                this.injectTimer = null;
                this._tryInjectCallBar();
            }, 250);
        });
        this.domObserver.observe(document.body, { childList: true, subtree: true });

        if (this.statusTimer) clearInterval(this.statusTimer);
        this.statusTimer = setInterval(() => {
            if (this.pillEl && document.contains(this.pillEl)) {
                this._pollZekamStatus();
            }
        }, 2500);
    }

    _stopCallBarObserver() {
        if (this.domObserver) {
            this.domObserver.disconnect();
            this.domObserver = null;
        }
        if (this.injectTimer) {
            clearTimeout(this.injectTimer);
            this.injectTimer = null;
        }
        if (this.statusTimer) {
            clearInterval(this.statusTimer);
            this.statusTimer = null;
        }
    }

    _removeCallBarUI() {
        this._closePopover();
        document.querySelectorAll(".zekam-call-pill").forEach(el => el.remove());
        this.pillEl = null;
    }

    _findCallControlBar() {
        // Locate Discord's floating bottom voice call bar (holding [Mic|Cam] [Share|Activities|Soundboard|...] [Red Hangup])
        const candidates = document.querySelectorAll(
            'button[aria-label*="Отключиться"], button[aria-label*="Disconnect"], button[aria-label*="Покинуть"], button[aria-label*="Leave Call"], button[class*="disconnect"]'
        );
        for (const btn of candidates) {
            const rect = btn.getBoundingClientRect();
            // Bottom call bar disconnect button is large (40..64px tall), unlike small sidebar icon (~32px)
            if (rect.width < 38 || rect.height < 38 || rect.top < window.innerHeight * 0.45) continue;

            // Walk up 1..3 levels to find the horizontal row holding the pill groups & hangup button
            let child = btn;
            let parent = btn.parentElement;
            for (let depth = 0; depth < 3 && parent; depth++) {
                const st = getComputedStyle(parent);
                const pr = parent.getBoundingClientRect();
                if (
                    st.display.includes("flex") &&
                    st.flexDirection !== "column" &&
                    parent.children.length >= 2 &&
                    pr.width >= 220 &&
                    pr.height >= 40 &&
                    pr.height <= 110
                ) {
                    return { bar: parent, beforeNode: child };
                }
                child = parent;
                parent = parent.parentElement;
            }
        }
        return null;
    }

    _tryInjectCallBar() {
        if (!this.running || !this.settings.showCallControls) return;
        if (this.pillEl && document.contains(this.pillEl)) return;

        const found = this._findCallControlBar();
        if (!found) return;
        const { bar, beforeNode } = found;
        if (bar.querySelector(".zekam-call-pill")) return;

        const pill = document.createElement("div");
        pill.className = "zekam-call-pill";

        const btnMenu = document.createElement("button");
        btnMenu.className = "zekam-bar-btn";
        btnMenu.dataset.zkRole = "menu";
        btnMenu.title = "Панель управления Zekam";
        btnMenu.innerHTML = ZEKAM_LOGO_SVG;
        btnMenu.addEventListener("click", (e) => {
            e.stopPropagation();
            if (this.popoverEl) this._closePopover();
            else this._openPopover(pill);
        });

        const btnFreeze = document.createElement("button");
        btnFreeze.className = "zekam-bar-btn";
        btnFreeze.dataset.zkRole = "freeze";
        btnFreeze.title = "Стоп-кадр Zekam";
        btnFreeze.textContent = "❄";
        btnFreeze.addEventListener("click", (e) => {
            e.stopPropagation();
            this._sendZekamCmd("freeze");
        });

        const btnBlur = document.createElement("button");
        btnBlur.className = "zekam-bar-btn";
        btnBlur.dataset.zkRole = "blur";
        btnBlur.title = "Размытие фона Zekam";
        btnBlur.innerHTML = `<svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><circle cx="12" cy="8" r="3.5"/><path d="M5.5 19a6.5 6.5 0 0 1 13 0"/><path d="M3 5h2M19 5h2M3 10h1.5M19.5 10H21" opacity="0.7"/></svg>`;
        btnBlur.addEventListener("click", (e) => {
            e.stopPropagation();
            const nextMode = this.zekamState.bgMode === "blur" ? "none" : "blur";
            this._sendZekamCmd("bg_mode", nextMode);
        });

        pill.appendChild(btnMenu);
        pill.appendChild(btnFreeze);
        pill.appendChild(btnBlur);

        bar.insertBefore(pill, beforeNode);
        this.pillEl = pill;
        this._pollZekamStatus();
    }

    async _pollZekamStatus() {
        try {
            const r = await fetch(`${ZEKAM_BASE_URL}/status`, { method: "GET", mode: "cors" });
            if (!r.ok) throw new Error("not ok");
            const data = await r.json();
            this.zekamOnline = true;
            this.zekamState = { ...this.zekamState, ...data };
        } catch (_) {
            this.zekamOnline = false;
        }
        this._syncCallBarVisuals();
        if (this.popoverEl) this._renderPopoverContent();
    }

    async _sendZekamCmd(action, value = "") {
        try {
            const qs = value !== "" ? `action=${encodeURIComponent(action)}&value=${encodeURIComponent(value)}` : `action=${encodeURIComponent(action)}`;
            const r = await fetch(`${ZEKAM_BASE_URL}/cmd?${qs}`, { method: "GET", mode: "cors" });
            const data = await r.json();
            this.zekamOnline = true;
            if (data && data.ok === false && data.error) {
                this._toast(data.error, "warning", 2500);
            } else if (data && typeof data === "object" && "bgMode" in data) {
                this.zekamState = { ...this.zekamState, ...data };
            }
        } catch (_) {
            this.zekamOnline = false;
            this._toast("Zekam не запущен — открой Zekam.exe на ПК", "error", 2800);
        }
        this._syncCallBarVisuals();
        if (this.popoverEl) this._renderPopoverContent();
    }

    _syncCallBarVisuals() {
        if (!this.pillEl || !document.contains(this.pillEl)) return;
        const btnFreeze = this.pillEl.querySelector('[data-zk-role="freeze"]');
        const btnBlur = this.pillEl.querySelector('[data-zk-role="blur"]');
        if (btnFreeze) {
            btnFreeze.classList.toggle("zk-active-amber", Boolean(this.zekamOnline && this.zekamState.frozen));
        }
        if (btnBlur) {
            btnBlur.classList.toggle("zk-active-mint", Boolean(this.zekamOnline && this.zekamState.bgMode === "blur"));
        }
    }

    _openPopover(anchorEl) {
        this._closePopover();
        const pop = document.createElement("div");
        pop.className = "zekam-popover";
        pop.addEventListener("mousedown", (e) => e.stopPropagation());
        document.body.appendChild(pop);
        this.popoverEl = pop;

        this._renderPopoverContent();
        this._positionPopover(anchorEl);
        this._pollZekamStatus().then(() => this._positionPopover(anchorEl));
    }

    _positionPopover(anchorEl) {
        if (!this.popoverEl || !anchorEl || !document.contains(anchorEl)) return;
        const ar = anchorEl.getBoundingClientRect();
        const pr = this.popoverEl.getBoundingClientRect();
        let left = ar.left + ar.width / 2 - pr.width / 2;
        left = Math.max(12, Math.min(window.innerWidth - pr.width - 12, left));
        const top = Math.max(12, ar.top - pr.height - 12);
        this.popoverEl.style.left = `${Math.round(left)}px`;
        this.popoverEl.style.top = `${Math.round(top)}px`;
    }

    _closePopover() {
        if (this.popoverEl) {
            this.popoverEl.remove();
            this.popoverEl = null;
        }
    }

    _onDocClickClosePopover(e) {
        if (!this.popoverEl) return;
        if (this.popoverEl.contains(e.target)) return;
        if (this.pillEl && this.pillEl.contains(e.target)) return;
        this._closePopover();
    }

    _onKeyDown(e) {
        if (e.key === "Escape" && this.popoverEl) this._closePopover();
    }

    _renderPopoverContent() {
        const pop = this.popoverEl;
        if (!pop) return;
        const st = this.zekamState;

        pop.innerHTML = "";

        // Header
        const hdr = document.createElement("div");
        hdr.className = "zekam-pop-hdr";
        hdr.innerHTML = `
            <div class="zekam-pop-brand">
                ${ZEKAM_LOGO_SVG}
                <div>
                    <div class="zekam-pop-title">Zekam</div>
                    <div class="zekam-pop-sub">
                        <span class="zekam-dot ${this.zekamOnline ? "live" : ""}"></span>
                        <span>${!this.zekamOnline ? "Не запущен" : st.connected ? "Смартфон в эфире" : "Ожидание телефона"}</span>
                    </div>
                </div>
            </div>
        `;
        if (this.zekamOnline) {
            const openBtn = document.createElement("button");
            openBtn.className = "zekam-open-btn";
            openBtn.textContent = "Открыть";
            openBtn.onclick = () => {
                this._sendZekamCmd("show_window");
                this._closePopover();
            };
            hdr.appendChild(openBtn);
        }
        pop.appendChild(hdr);

        if (!this.zekamOnline) {
            const off = document.createElement("div");
            off.className = "zekam-offline";
            off.textContent = "Запусти Zekam.exe на ПК, чтобы управлять фоном, размытием, вспышкой и зумом прямо отсюда.";
            pop.appendChild(off);
            return;
        }

        // Background mode segment
        const bgLbl = document.createElement("div");
        bgLbl.className = "zekam-sec-lbl";
        bgLbl.innerHTML = `<span>Фон камеры</span>`;
        pop.appendChild(bgLbl);

        const seg = document.createElement("div");
        seg.className = "zekam-seg";
        [
            { id: "none", label: "Обычный" },
            { id: "blur", label: "Размытие" },
            { id: "image", label: "Картинка" }
        ].forEach(opt => {
            const b = document.createElement("button");
            b.textContent = opt.label;
            if (st.bgMode === opt.id) b.className = "active";
            b.onclick = () => this._sendZekamCmd("bg_mode", opt.id);
            seg.appendChild(b);
        });
        pop.appendChild(seg);

        // Blur strength slider when blur active
        if (st.bgMode === "blur") {
            const blLbl = document.createElement("div");
            blLbl.className = "zekam-sec-lbl";
            blLbl.innerHTML = `<span>Сила размытия</span><span style="color:#b7f397">${st.blurStrength || 55}%</span>`;
            pop.appendChild(blLbl);
            const slider = document.createElement("input");
            slider.type = "range";
            slider.min = "15";
            slider.max = "100";
            slider.value = String(st.blurStrength || 55);
            slider.className = "zekam-range";
            slider.oninput = () => {
                st.blurStrength = Number(slider.value);
                blLbl.lastChild.textContent = `${st.blurStrength}%`;
            };
            slider.onchange = () => this._sendZekamCmd("blur", String(slider.value));
            pop.appendChild(slider);
        }

        // Quick Action Tiles
        const qLbl = document.createElement("div");
        qLbl.className = "zekam-sec-lbl";
        qLbl.textContent = "Быстрые действия";
        pop.appendChild(qLbl);

        const grid = document.createElement("div");
        grid.className = "zekam-grid";
        const tiles = [
            { icon: "❄", label: "Стоп-кадр", cls: st.frozen ? "amber" : "", fn: () => this._sendZekamCmd("freeze") },
            { icon: "⇄", label: "Зеркало", cls: st.flipH ? "active" : "", fn: () => this._sendZekamCmd("mirror") },
            { icon: "◑", label: "Ч/Б", cls: st.bw ? "active" : "", fn: () => this._sendZekamCmd("bw") },
            { icon: "🖼", label: "Стикер", cls: st.fgEnabled ? "active" : "", fn: () => this._sendZekamCmd("fg_toggle") },
            {
                icon: "🔦",
                label: "Вспышка",
                cls: st.flashOn ? "amber" : "",
                fn: () => {
                    st.flashOn = !st.flashOn;
                    this._sendZekamCmd("flash", st.flashOn ? "true" : "false");
                }
            },
            { icon: "🔄", label: "Камера", cls: "", fn: () => this._sendZekamCmd("switch_cam") }
        ];
        tiles.forEach(t => {
            const btn = document.createElement("button");
            btn.className = `zekam-tile ${t.cls}`;
            btn.innerHTML = `<span style="font-size:15px">${t.icon}</span><span>${t.label}</span>`;
            btn.onclick = t.fn;
            grid.appendChild(btn);
        });
        pop.appendChild(grid);

        // Phone Zoom & Lenses
        const zLbl = document.createElement("div");
        zLbl.className = "zekam-sec-lbl";
        zLbl.innerHTML = `<span>Зум и объективы</span><span style="color:#b7f397">${(st.zoomVal || 1.0).toFixed(1)}×</span>`;
        pop.appendChild(zLbl);

        const lRow = document.createElement("div");
        lRow.className = "zekam-lens-row";
        [
            { label: "0.6×", action: "zoom", val: "0.6", z: 0.6 },
            { label: "1×", action: "zoom", val: "1.0", z: 1.0 },
            { label: "2×", action: "zoom", val: "2.0", z: 2.0 },
            { label: "3×", action: "zoom", val: "3.0", z: 3.0 }
        ].forEach(l => {
            const b = document.createElement("button");
            b.className = "zekam-lens-btn";
            b.textContent = l.label;
            b.onclick = () => {
                st.zoomVal = l.z;
                this._sendZekamCmd(l.action, l.val);
            };
            lRow.appendChild(b);
        });
        const zSlider = document.createElement("input");
        zSlider.type = "range";
        zSlider.min = "1.0";
        zSlider.max = "5.0";
        zSlider.step = "0.1";
        zSlider.value = String(Math.max(1.0, Math.min(5.0, st.zoomVal || 1.0)));
        zSlider.className = "zekam-range";
        zSlider.style.margin = "0 0 0 4px";
        let lastZoomSend = 0;
        zSlider.oninput = () => {
            st.zoomVal = parseFloat(zSlider.value);
            zLbl.lastChild.textContent = `${st.zoomVal.toFixed(1)}×`;
            const now = Date.now();
            if (now - lastZoomSend >= 45) {
                lastZoomSend = now;
                this._sendZekamCmd("zoom", st.zoomVal.toFixed(2));
            }
        };
        zSlider.onchange = () => {
            st.zoomVal = parseFloat(zSlider.value);
            this._sendZekamCmd("zoom", st.zoomVal.toFixed(2));
        };
        lRow.appendChild(zSlider);
        pop.appendChild(lRow);

        // Quick SoundFX triggers (if any have images)
        if (Array.isArray(st.triggers) && st.triggers.length > 0) {
            const trLbl = document.createElement("div");
            trLbl.className = "zekam-sec-lbl";
            trLbl.textContent = "Запустить мем на камеру";
            pop.appendChild(trLbl);

            const trWrap = document.createElement("div");
            trWrap.className = "zekam-triggers";
            st.triggers.forEach(tr => {
                const chip = document.createElement("button");
                chip.className = "zekam-tr-chip";
                chip.textContent = `▶ ${tr.soundName}`;
                chip.onclick = () => this._sendZekamCmd("trigger", tr.soundName);
                trWrap.appendChild(chip);
            });
            pop.appendChild(trWrap);
        }
    }

    // ==================== CAMERA 1080p 60 FPS PATCHES ====================

    _installBrowserPatches() {
        const mediaDevices = globalThis.navigator && globalThis.navigator.mediaDevices;
        if (mediaDevices && typeof mediaDevices.getUserMedia === "function") {
            this._patchManual(mediaDevices, "getUserMedia", original => {
                const plugin = this;
                return function patchedGetUserMedia(constraints) {
                    const requested = plugin._rewriteCameraConstraints(constraints);
                    const result = original.call(this, requested);
                    return Promise.resolve(result).then(stream => {
                        plugin._rememberCameraStream(stream);
                        return stream;
                    });
                };
            });
        }

        const trackPrototype = globalThis.MediaStreamTrack && globalThis.MediaStreamTrack.prototype;
        if (trackPrototype && typeof trackPrototype.clone === "function") {
            this._patchManual(trackPrototype, "clone", original => {
                const plugin = this;
                return function patchedClone() {
                    const clone = original.call(this);
                    if (plugin._isCameraTrack(this)) plugin._rememberCameraTrack(clone);
                    return clone;
                };
            });
        }

        const peerPrototype = globalThis.RTCPeerConnection && globalThis.RTCPeerConnection.prototype;
        if (peerPrototype) {
            if (typeof peerPrototype.addTrack === "function") {
                this._patchManual(peerPrototype, "addTrack", original => {
                    const plugin = this;
                    return function patchedAddTrack(track, ...streams) {
                        const sender = original.call(this, track, ...streams);
                        plugin._rememberPeer(this);
                        plugin.senderPeers.set(sender, this);
                        if (plugin._isCameraTrack(track)) plugin._prepareCameraSender(this, sender);
                        return sender;
                    };
                });
            }

            if (typeof peerPrototype.addTransceiver === "function") {
                this._patchManual(peerPrototype, "addTransceiver", original => {
                    const plugin = this;
                    return function patchedAddTransceiver(trackOrKind, init) {
                        const transceiver = original.call(this, trackOrKind, init);
                        plugin._rememberPeer(this);
                        if (transceiver && transceiver.sender) {
                            plugin.senderPeers.set(transceiver.sender, this);
                            if (plugin._isCameraTrack(trackOrKind)) {
                                plugin._prepareCameraSender(this, transceiver.sender);
                            }
                        }
                        return transceiver;
                    };
                });
            }
        }

        const senderPrototype = globalThis.RTCRtpSender && globalThis.RTCRtpSender.prototype;
        if (senderPrototype && typeof senderPrototype.replaceTrack === "function") {
            this._patchManual(senderPrototype, "replaceTrack", original => {
                const plugin = this;
                return function patchedReplaceTrack(track) {
                    const result = original.call(this, track);
                    return Promise.resolve(result).then(value => {
                        const peer = plugin.senderPeers.get(this);
                        if (plugin._isCameraTrack(track) && peer) plugin._prepareCameraSender(peer, this);
                        else if (!plugin._isCameraTrack(track)) plugin._restoreSender(this);
                        return value;
                    });
                };
            });
        }
    }

    _installNativeQualityPatches() {
        const webpack = this.api.Webpack || (globalThis.BdApi && globalThis.BdApi.Webpack);
        if (!webpack || typeof webpack.getModule !== "function") return;

        const hasMethods = methods => value => {
            const target = value && value.prototype;
            return Boolean(target && methods.every(method => typeof target[method] === "function"));
        };
        const findExport = filter => {
            try { return webpack.getModule(filter, { searchExports: true }); }
            catch (_) { return null; }
        };

        const VideoQualityManager = findExport(hasMethods([
            "getQuality",
            "getVideoQuality",
            "applyQualityConstraints"
        ]));
        if (VideoQualityManager && VideoQualityManager.prototype) {
            this._patchNativeQualityManager(VideoQualityManager.prototype);
        }

        const BaseConnection = findExport(hasMethods([
            "getStreamParameters",
            "updateVideoQuality",
            "initializeStreamParameters"
        ]));
        if (BaseConnection && BaseConnection.prototype) {
            this._patchNativeConnection(BaseConnection.prototype);
        }
    }

    _patchNativeQualityManager(prototype) {
        for (const key of ["getQuality", "getVideoQuality", "applyQualityConstraints"]) {
            if (typeof prototype[key] !== "function") continue;
            this.api.Patcher.after(prototype, key, (_thisArg, _args, res) => {
                return this._transformResult(res, value => this._overrideNativeQuality(value));
            });
        }
    }

    _patchNativeConnection(prototype) {
        if (typeof prototype.getStreamParameters === "function") {
            this.api.Patcher.after(prototype, "getStreamParameters", (thisArg, _args, res) => {
                this._rememberNativeConnection(thisArg);
                return this._transformResult(res, value => this._patchNativeParameterTree(value));
            });
        }

        for (const key of ["initializeStreamParameters", "updateVideoQuality", "applyVideoQualityMode", "applyQualityConstraints"]) {
            if (typeof prototype[key] !== "function") continue;
            this.api.Patcher.after(prototype, key, (thisArg, _args, res) => {
                this._rememberNativeConnection(thisArg);
                return this._transformResult(res, value => {
                    this._applyNativeConnectionState(thisArg);
                    return value;
                });
            });
        }
    }

    _transformResult(result, transform) {
        const safelyTransform = value => {
            try { return transform(value); }
            catch (_) { return value; }
        };
        if (result && typeof result.then === "function") return result.then(safelyTransform);
        return safelyTransform(result);
    }

    _getNativeProfile() {
        const [width, height] = this.settings.resolution.split("x").map(Number);
        const maxBitrate = this.settings.maxBitrateKbps * 1000;
        const minBitrate = this.settings.minBitrateKbps * 1000;
        return {
            width,
            height,
            fps: this.settings.fps,
            pixelCount: width * height,
            minBitrate,
            targetBitrate: maxBitrate,
            maxBitrate
        };
    }

    _overrideNativeQuality(value) {
        if (!this.running || !this.settings.enabled || !value || typeof value !== "object") return value;
        if (Array.isArray(value)) {
            for (const item of value) this._overrideNativeQuality(item);
            return value;
        }

        const profile = this._getNativeProfile();
        value.capture = {
            ...(value.capture || {}),
            width: profile.width,
            height: profile.height,
            framerate: profile.fps,
            frameRate: profile.fps,
            pixelCount: profile.pixelCount
        };
        value.encode = {
            ...(value.encode || {}),
            width: profile.width,
            height: profile.height,
            framerate: profile.fps,
            frameRate: profile.fps,
            pixelCount: profile.pixelCount
        };
        value.bitrateMin = profile.minBitrate;
        value.bitrateTarget = profile.targetBitrate;
        value.bitrateMax = profile.maxBitrate;

        if (value.quality && typeof value.quality === "object") this._patchNativeParameterTree(value.quality);
        if (value.constraints && typeof value.constraints === "object") this._patchNativeParameterTree(value.constraints);
        return value;
    }

    _patchNativeParameterTree(value, seen = new WeakSet()) {
        if (!this.running || !this.settings.enabled || !value || typeof value !== "object") return value;
        if (seen.has(value)) return value;
        seen.add(value);

        if (Array.isArray(value)) {
            for (const item of value) this._patchNativeParameterTree(item, seen);
            return value;
        }

        const parameterKeys = [
            "maxBitrate", "minBitrate", "targetBitrate", "maxFrameRate",
            "maxFramerate", "maxPixelCount", "maxResolution", "encodingVideoBitRate",
            "encodingVideoMaxBitRate", "encodingVideoWidth", "encodingVideoHeight"
        ];
        if (parameterKeys.some(key => key in value)) {
            const profile = this._getNativeProfile();
            value.minBitrate = profile.minBitrate;
            value.targetBitrate = profile.targetBitrate;
            value.maxBitrate = profile.maxBitrate;
            value.maxFrameRate = profile.fps;
            value.maxFramerate = profile.fps;
            value.maxPixelCount = profile.pixelCount;
            value.maxResolution = { type: "fixed", width: profile.width, height: profile.height };
            value.encodingVideoWidth = profile.width;
            value.encodingVideoHeight = profile.height;
            value.encodingVideoFrameRate = profile.fps;
            value.encodingVideoBitRate = profile.targetBitrate;
            value.encodingVideoMinBitRate = profile.minBitrate;
            value.encodingVideoMaxBitRate = profile.maxBitrate;
        }

        for (const key of ["videoStreamParameters", "streamParameters", "parameters", "encodings", "video", "quality", "constraints"]) {
            if (value[key] && typeof value[key] === "object") this._patchNativeParameterTree(value[key], seen);
        }
        return value;
    }

    _rememberNativeConnection(connection) {
        if (connection) this.nativeConnections.add(connection);
    }

    _applyNativeConnectionState(connection) {
        if (!this.running || !this.settings.enabled || !connection) return;
        this._rememberNativeConnection(connection);
        this._patchNativeParameterTree(connection.videoStreamParameters);
        this._patchNativeParameterTree(connection.streamParameters);
    }

    _refreshNativeConnections() {
        if (!this.running || !this.settings.enabled) return;
        for (const connection of this.nativeConnections) {
            this._applyNativeConnectionState(connection);
            this._requestNativeQualityUpdate(connection);
        }
    }

    _requestNativeQualityUpdate(connection) {
        if (!connection || typeof connection.updateVideoQuality !== "function") return;
        if (this.nativeConnectionUpdating.has(connection)) return;
        this.nativeConnectionUpdating.add(connection);
        try {
            const result = connection.updateVideoQuality();
            if (result && typeof result.finally === "function") {
                result.finally(() => this.nativeConnectionUpdating.delete(connection));
            } else {
                this.nativeConnectionUpdating.delete(connection);
            }
        } catch (_) {
            this.nativeConnectionUpdating.delete(connection);
        }
    }

    _patchManual(object, key, createReplacement) {
        const original = object[key];
        const replacement = createReplacement(original);
        try {
            object[key] = replacement;
            if (object[key] !== replacement) throw new Error("method is not writable");
        } catch (_) {
            return;
        }

        this.restorePatches.push(() => {
            try {
                if (object[key] === replacement) object[key] = original;
            } catch (_) {}
        });
    }

    _rewriteCameraConstraints(constraints) {
        if (!this.running || !this.settings.enabled || !constraints || !constraints.video) return constraints;

        const [width, height] = this.settings.resolution.split("x").map(Number);
        const video = constraints.video === true ? {} : { ...constraints.video };
        video.width = this._withIdeal(video.width, width);
        video.height = this._withIdeal(video.height, height);
        video.frameRate = this._withIdeal(video.frameRate, this.settings.fps);
        if (video.resizeMode === undefined) video.resizeMode = "crop-and-scale";

        return { ...constraints, video };
    }

    _withIdeal(existing, ideal) {
        if (existing && typeof existing === "object" && "exact" in existing) return existing;
        if (existing && typeof existing === "object") return { ...existing, ideal };
        return { ideal };
    }

    _rememberCameraStream(stream) {
        if (!stream || typeof stream.getVideoTracks !== "function") return;
        for (const track of stream.getVideoTracks()) this._rememberCameraTrack(track);
    }

    _rememberCameraTrack(track) {
        if (!track || track.kind !== "video" || this.cameraTrackLookup.has(track)) return;
        this.cameraTracks.add(track);
        this.cameraTrackLookup.add(track);
        track.addEventListener("ended", () => this.cameraTracks.delete(track), { once: true });
    }

    _rememberPeer(peer) {
        if (!peer || this.peers.has(peer)) return;
        this.peers.add(peer);
        const onConnectionStateChange = () => {
            if (peer.connectionState === "closed" || peer.connectionState === "failed") {
                this.peers.delete(peer);
                this.peerListeners.delete(peer);
            }
        };
        peer.addEventListener("connectionstatechange", onConnectionStateChange);
        this.peerListeners.set(peer, onConnectionStateChange);
    }

    _isCameraTrack(track) {
        return Boolean(track && track.kind === "video" && this.cameraTrackLookup.has(track));
    }

    _prepareCameraSender(peer, sender) {
        if (!this.running || !this.settings.enabled || !sender) return;
        this._setCodecPreference(peer, sender);
        this._applySenderParameters(sender).catch(() => {});
    }

    _findTransceiver(peer, sender) {
        if (!peer || typeof peer.getTransceivers !== "function") return null;
        return peer.getTransceivers().find(transceiver => transceiver.sender === sender) || null;
    }

    _setCodecPreference(peer, sender) {
        const requestedCodec = this.settings.codec;
        if (requestedCodec === "auto" || this.codecSelections.get(sender) === requestedCodec) return;

        const transceiver = this._findTransceiver(peer, sender);
        const getCapabilities = globalThis.RTCRtpSender && globalThis.RTCRtpSender.getCapabilities;
        if (!transceiver || typeof transceiver.setCodecPreferences !== "function" || typeof getCapabilities !== "function") return;

        try {
            const capabilities = getCapabilities.call(globalThis.RTCRtpSender, "video");
            const codecs = capabilities && Array.isArray(capabilities.codecs) ? capabilities.codecs : [];
            const requested = codecs.filter(codec => String(codec.mimeType).toLowerCase() === requestedCodec);
            if (!requested.length) return;
            const remaining = codecs.filter(codec => !requested.includes(codec));
            transceiver.setCodecPreferences([...requested, ...remaining]);
            this.codecSelections.set(sender, requestedCodec);
        } catch (_) {}
    }

    _snapshotBaseline(sender, parameters) {
        if (this.senderBaselines.has(sender)) return;
        const encodings = (parameters.encodings || []).map(encoding => {
            const snapshot = {};
            for (const property of ["maxBitrate", "maxFramerate", "scaleResolutionDownBy"]) {
                if (Object.prototype.hasOwnProperty.call(encoding, property)) snapshot[property] = encoding[property];
            }
            return snapshot;
        });
        const baseline = { encodings };
        if (Object.prototype.hasOwnProperty.call(parameters, "degradationPreference")) {
            baseline.degradationPreference = parameters.degradationPreference;
        }
        this.senderBaselines.set(sender, baseline);
    }

    async _applySenderParameters(sender, requestedBitrateKbps = null) {
        if (!this.running || !this.settings.enabled || !sender || !this._isCameraTrack(sender.track)) return;
        if (typeof sender.getParameters !== "function" || typeof sender.setParameters !== "function") return;

        const parameters = sender.getParameters();
        if (!parameters) return;
        this._snapshotBaseline(sender, parameters);
        if (!Array.isArray(parameters.encodings) || !parameters.encodings.length) parameters.encodings = [{}];

        const bitrateKbps = clamp(
            Math.round(requestedBitrateKbps || this.settings.maxBitrateKbps),
            this.settings.minBitrateKbps,
            this.settings.maxBitrateKbps
        );
        for (const encoding of parameters.encodings) {
            encoding.maxBitrate = bitrateKbps * 1000;
            encoding.maxFramerate = this.settings.fps;
            encoding.scaleResolutionDownBy = 1;
        }
        parameters.degradationPreference = "maintain-framerate";

        await sender.setParameters(parameters);
        this.appliedSenders.add(sender);
    }

    _restoreSender(sender) {
        const baseline = this.senderBaselines.get(sender);
        if (!baseline || !sender || typeof sender.getParameters !== "function" || typeof sender.setParameters !== "function") return;

        try {
            const parameters = sender.getParameters();
            if (!parameters || !Array.isArray(parameters.encodings)) return;
            for (let index = 0; index < parameters.encodings.length; index++) {
                const encoding = parameters.encodings[index];
                const original = baseline.encodings[index] || {};
                for (const property of ["maxBitrate", "maxFramerate", "scaleResolutionDownBy"]) {
                    if (Object.prototype.hasOwnProperty.call(original, property)) encoding[property] = original[property];
                    else delete encoding[property];
                }
            }
            if (Object.prototype.hasOwnProperty.call(baseline, "degradationPreference")) {
                parameters.degradationPreference = baseline.degradationPreference;
            } else {
                delete parameters.degradationPreference;
            }
            Promise.resolve(sender.setParameters(parameters)).catch(() => {});
        } catch (_) {
        } finally {
            this.appliedSenders.delete(sender);
            this.adaptiveBitrates.delete(sender);
            this.previousStats.delete(sender);
        }
    }

    _refreshActiveCameraSenders(updateCodec = false) {
        if (!this.running || !this.settings.enabled) return;
        for (const peer of [...this.peers]) {
            if (peer.connectionState === "closed" || peer.connectionState === "failed") {
                this.peers.delete(peer);
                continue;
            }
            if (typeof peer.getSenders !== "function") continue;
            for (const sender of peer.getSenders()) {
                if (!this._isCameraTrack(sender.track)) continue;
                this.senderPeers.set(sender, peer);
                if (updateCodec) this._setCodecPreference(peer, sender);
                this._applySenderParameters(sender).catch(() => {});
            }
        }
    }

    _startAdaptiveLoop() {
        if (this.adaptiveTimer) clearInterval(this.adaptiveTimer);
        this.adaptiveTimer = setInterval(() => this._runAdaptiveBitrate(), 2500);
    }

    async _runAdaptiveBitrate() {
        if (!this.running || !this.settings.enabled || !this.settings.adaptiveBitrate || this.adaptiveBusy) return;
        this.adaptiveBusy = true;
        try {
            const cameraSenders = [];
            for (const peer of this.peers) {
                if (typeof peer.getSenders !== "function") continue;
                for (const sender of peer.getSenders()) {
                    if (this._isCameraTrack(sender.track) && typeof sender.getStats === "function") cameraSenders.push(sender);
                }
            }
            await Promise.all(cameraSenders.map(sender => this._adaptSenderBitrate(sender)));
        } catch (_) {
        } finally {
            this.adaptiveBusy = false;
        }
    }

    async _adaptSenderBitrate(sender) {
        const report = await sender.getStats();
        let outbound = null;
        const remoteInboundCandidates = [];
        report.forEach(stat => {
            if (stat.type === "outbound-rtp" && (stat.kind === "video" || stat.mediaType === "video") && !stat.isRemote) {
                outbound = stat;
            }
            if (stat.type === "remote-inbound-rtp" && (stat.kind === "video" || stat.mediaType === "video")) {
                remoteInboundCandidates.push(stat);
            }
        });
        if (!outbound) return;

        const remoteInbound = remoteInboundCandidates.find(stat => stat.localId === outbound.id)
            || remoteInboundCandidates[0]
            || null;

        const previous = this.previousStats.get(sender);
        this.previousStats.set(sender, {
            packetsSent: Number(outbound.packetsSent) || 0,
            packetsLost: Number((remoteInbound && remoteInbound.packetsLost) || outbound.packetsLost) || 0
        });
        if (!previous) return;

        const sent = Math.max(0, (Number(outbound.packetsSent) || 0) - previous.packetsSent);
        const lostNow = Number((remoteInbound && remoteInbound.packetsLost) || outbound.packetsLost) || 0;
        const lost = Math.max(0, lostNow - previous.packetsLost);
        if (!sent) return;

        const rawFractionLost = remoteInbound && Number(remoteInbound.fractionLost);
        const fractionLost = Number.isFinite(rawFractionLost)
            ? (rawFractionLost > 1 ? rawFractionLost / 255 : rawFractionLost)
            : null;
        const lossRate = fractionLost === null ? lost / Math.max(1, sent + lost) : fractionLost;
        const rtt = (remoteInbound && remoteInbound.roundTripTime) || outbound.roundTripTime;
        const rttMs = Number.isFinite(rtt) ? rtt * 1000 : 0;
        const current = this.adaptiveBitrates.get(sender) || this.settings.maxBitrateKbps;
        let next = current;

        if (lossRate >= 0.05 || rttMs >= 350) next = Math.floor(current * 0.80);
        else if (lossRate <= 0.01 && (!rttMs || rttMs <= 250)) next = Math.ceil(current * 1.08);

        next = clamp(next, this.settings.minBitrateKbps, this.settings.maxBitrateKbps);
        if (next === current) return;

        this.adaptiveBitrates.set(sender, next);
        await this._applySenderParameters(sender, next);
    }

    _getCodecOptions() {
        const options = [{ label: "Автоматически (Discord/WebRTC)", value: "auto" }];
        const getCapabilities = globalThis.RTCRtpSender && globalThis.RTCRtpSender.getCapabilities;
        if (typeof getCapabilities !== "function") return options;

        try {
            const capabilities = getCapabilities.call(globalThis.RTCRtpSender, "video");
            const seen = new Set();
            for (const codec of (capabilities && capabilities.codecs) || []) {
                const mimeType = String(codec.mimeType || "").toLowerCase();
                if (!mimeType || PRIMARY_VIDEO_CODECS.has(mimeType) || seen.has(mimeType)) continue;
                seen.add(mimeType);
                options.push({ label: mimeType.replace("video/", "").toUpperCase(), value: mimeType });
            }
        } catch (_) {}
        return options;
    }

    _toast(message, type = "info", timeout = 4000) {
        try { this.api.UI.showToast(message, { type, timeout }); } catch (_) {}
    }
};

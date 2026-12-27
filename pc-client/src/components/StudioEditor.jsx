import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";

function readImageAsDataUrl(file, maxDim = 1280) {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onerror = reject;
    reader.onload = () => {
      const img = new Image();
      img.onerror = reject;
      img.onload = () => {
        const scale = Math.min(1, maxDim / Math.max(img.width, img.height));
        const w = Math.max(1, Math.round(img.width * scale));
        const h = Math.max(1, Math.round(img.height * scale));
        const canvas = document.createElement("canvas");
        canvas.width = w;
        canvas.height = h;
        const ctx = canvas.getContext("2d");
        ctx.drawImage(img, 0, 0, w, h);
        const isPngOrWebp = file.type === "image/png" || file.type === "image/webp";
        resolve({
          dataUrl: canvas.toDataURL(isPngOrWebp ? "image/png" : "image/jpeg", 0.9),
          aspect: w / h,
        });
      };
      img.src = reader.result;
    };
    reader.readAsDataURL(file);
  });
}

const ANIMATION_IDS = [
  "flash", "pop", "bounce", "zoom_in", "zoom_out", "slide_up", "drop_top",
  "drive_by", "drive_left", "shake", "heartbeat", "squash", "glitch", "fly_away",
];

export default function StudioEditor({
  open,
  onClose,
  effects,
  onChangeEffects,
  presets,
  onSavePreset,
  onApplyPreset,
  onDeletePreset,
  lastDiscordSound,
  transformTarget, // null | { kind: "bg" } | { kind: "fg" } | { kind: "sound", id: string }
  onSetTransformTarget,
  bdPluginInstalled,
  onInstallBdPlugin,
  notify,
  t,
}) {
  const [tab, setTab] = useState("bg");
  const [presetName, setPresetName] = useState("");
  const [newSoundName, setNewSoundName] = useState("");

  if (!open) return null;

  const patchBg = (patch) => onChangeEffects({ ...effects, bg: { ...effects.bg, ...patch } });
  const patchFg = (patch) => onChangeEffects({ ...effects, fg: { ...effects.fg, ...patch } });

  const handlePickBgImage = async (e) => {
    const file = e.target.files?.[0];
    if (!file) return;
    try {
      const { dataUrl } = await readImageAsDataUrl(file, 1280);
      patchBg({ mode: "image", imageDataUrl: dataUrl, x: 50, y: 50, w: 100, h: 100 });
      onSetTransformTarget({ kind: "bg" });
      notify(t.tBgLoaded);
    } catch {
      notify(t.tImgErr, true);
    }
    e.target.value = "";
  };

  const handlePickFgImage = async (e) => {
    const file = e.target.files?.[0];
    if (!file) return;
    try {
      const { dataUrl, aspect } = await readImageAsDataUrl(file, 1024);
      const h = 46;
      const w = Math.max(12, Math.min(90, Math.round((h * aspect) / (16 / 9))));
      patchFg({ enabled: true, imageDataUrl: dataUrl, x: 50, y: 50, w, h });
      onSetTransformTarget({ kind: "fg" });
      notify(t.tFgLoaded);
    } catch {
      notify(t.tImgErr, true);
    }
    e.target.value = "";
  };

  const updateTrigger = (id, patch) => {
    const next = effects.soundTriggers.map((t) => (t.id === id ? { ...t, ...patch } : t));
    onChangeEffects({ ...effects, soundTriggers: next });
  };

  const handlePickTriggerImg = async (id, e) => {
    const file = e.target.files?.[0];
    if (!file) return;
    try {
      const { dataUrl, aspect } = await readImageAsDataUrl(file, 900);
      const h = 65;
      const w = Math.max(15, Math.min(100, Math.round((h * aspect) / (16 / 9))));
      updateTrigger(id, { imageDataUrl: dataUrl, w, h });
      onSetTransformTarget({ kind: "sound", id });
      notify(t.tTrLoaded);
    } catch {
      notify(t.tImgErr, true);
    }
    e.target.value = "";
  };

  const addSoundTrigger = () => {
    const name = newSoundName.trim();
    if (!name) return;
    const item = {
      id: `snd_${Date.now()}`,
      soundName: name,
      imageDataUrl: null,
      holdMs: 350,
      fadeMs: 1100,
      w: 50,
      h: 65,
      x: 50,
      y: 50,
      layer: "fg",
      animation: "flash",
    };
    onChangeEffects({ ...effects, soundTriggers: [...effects.soundTriggers, item] });
    setNewSoundName("");
  };

  const removeSoundTrigger = (id) => {
    if (transformTarget?.kind === "sound" && transformTarget.id === id) {
      onSetTransformTarget(null);
    }
    onChangeEffects({
      ...effects,
      soundTriggers: effects.soundTriggers.filter((t) => t.id !== id),
    });
  };

  const testTrigger = async (soundName) => {
    try {
      const fired = await invoke("trigger_sound_effect", { soundName });
      if (!fired) notify(t.tAttachImgFirst, true);
    } catch {
      notify(t.tTestErr, true);
    }
  };

  return (
    <div
      onClick={(e) => e.stopPropagation()}
      className="absolute top-3 bottom-3 right-3 w-[364px] rounded-[28px] bg-[#181c16]/95 backdrop-blur-xl border border-white/10 shadow-2xl z-30 flex flex-col overflow-hidden"
    >
      {/* Header */}
      <div className="flex items-center justify-between px-5 pt-4 pb-3 shrink-0">
        <div>
          <h3 className="text-sm font-bold text-[#ecefe6]">{t.studioHeader}</h3>
          <p className="text-[11px] text-[#9aa494]">{t.studioSub}</p>
        </div>
        <button
          onClick={() => {
            onSetTransformTarget(null);
            onClose();
          }}
          className="w-8 h-8 rounded-full bg-[#242b20] hover:bg-[#313a2c] text-xs text-[#ecefe6] cursor-pointer"
        >
          ✕
        </button>
      </div>

      {/* Material You Pill Tabs */}
      <div className="px-4 pb-3 shrink-0">
        <div className="flex p-1 rounded-full bg-[#111510]">
          {[
            { id: "bg", label: t.tabBg },
            { id: "fg", label: t.tabFg },
            { id: "presets", label: t.tabPresets },
            { id: "sound", label: t.tabSound },
          ].map((tb) => (
            <button
              key={tb.id}
              onClick={() => {
                setTab(tb.id);
                if (tb.id !== "bg" && tb.id !== "fg" && tb.id !== "sound") onSetTransformTarget(null);
              }}
              className={`flex-1 py-1.5 rounded-full text-[11px] font-bold transition-all cursor-pointer ${
                tab === tb.id
                  ? "bg-[#b7f397] text-[#0e2d04]"
                  : "text-[#9aa494] hover:text-white"
              }`}
            >
              {tb.label}
            </button>
          ))}
        </div>
      </div>

      {/* Scrollable Body */}
      <div className="flex-1 overflow-y-auto px-4 pb-4 space-y-3.5">
        {/* ==================== TAB 1: BACKGROUND (BLUR / IMAGE) ==================== */}
        {tab === "bg" && (
          <div className="space-y-3.5">
            <div className="grid grid-cols-3 gap-1.5">
              {[
                { id: "none", label: t.bgNone },
                { id: "blur", label: t.bgBlur },
                { id: "image", label: t.bgImage },
              ].map((m) => (
                <button
                  key={m.id}
                  onClick={() => patchBg({ mode: m.id })}
                  className={`py-2.5 rounded-2xl text-xs font-bold transition-all cursor-pointer ${
                    effects.bg.mode === m.id
                      ? "bg-[#b7f397] text-[#0e2d04]"
                      : "bg-[#242b20] text-[#cfd6c8] hover:bg-[#2d3629]"
                  }`}
                >
                  {m.label}
                </button>
              ))}
            </div>

            {effects.bg.mode === "blur" && (
              <div className="p-3.5 rounded-2xl bg-[#20261d] space-y-2">
                <div className="flex justify-between text-xs">
                  <span className="text-[#cfd6c8]">{t.blurStrength}</span>
                  <span className="font-bold text-[#b7f397]">{effects.bg.blurStrength}%</span>
                </div>
                <input
                  type="range"
                  min={15}
                  max={100}
                  value={effects.bg.blurStrength}
                  onChange={(e) => patchBg({ blurStrength: Number(e.target.value) })}
                  className="w-full m3-slider"
                />
                <p className="text-[11px] text-[#8d9687]">{t.blurHint}</p>
              </div>
            )}

            {effects.bg.mode === "image" && (
              <div className="p-3.5 rounded-2xl bg-[#20261d] space-y-3">
                <div className="flex items-center justify-between">
                  <span className="text-xs font-semibold text-[#ecefe6]">{t.bgImgLabel}</span>
                  {effects.bg.imageDataUrl && (
                    <button
                      onClick={() => {
                        if (transformTarget?.kind === "bg") onSetTransformTarget(null);
                        patchBg({ imageDataUrl: null, mode: "none" });
                      }}
                      className="text-[11px] text-[#ffb4ab] hover:underline cursor-pointer"
                    >
                      {t.removeBtn}
                    </button>
                  )}
                </div>

                {effects.bg.imageDataUrl && (
                  <img
                    src={effects.bg.imageDataUrl}
                    alt="bg"
                    className="w-full h-28 object-cover rounded-xl bg-black/40"
                  />
                )}

                <label className="block w-full py-2.5 text-center rounded-full bg-[#334c27] text-[#d8fac2] text-xs font-bold cursor-pointer hover:brightness-110">
                  {effects.bg.imageDataUrl ? t.replaceBgImg : t.pickBgImg}
                  <input type="file" accept="image/*" onChange={handlePickBgImage} className="hidden" />
                </label>

                {effects.bg.imageDataUrl && (
                  <button
                    onClick={() =>
                      onSetTransformTarget(
                        transformTarget?.kind === "bg" ? null : { kind: "bg" }
                      )
                    }
                    className={`w-full py-2.5 rounded-full text-xs font-bold transition-all cursor-pointer ${
                      transformTarget?.kind === "bg"
                        ? "bg-[#b7f397] text-[#0e2d04]"
                        : "bg-[#2a3426] hover:bg-[#34422f] text-[#ecefe6]"
                    }`}
                  >
                    {transformTarget?.kind === "bg" ? t.finishTransform : t.freeTransformBg}
                  </button>
                )}
              </div>
            )}
          </div>
        )}

        {/* ==================== TAB 2: FOREGROUND OVERLAY (PHOTOSHOP FREE TRANSFORM) ==================== */}
        {tab === "fg" && (
          <div className="space-y-3">
            <div className="p-3.5 rounded-2xl bg-[#20261d] space-y-3">
              <div className="flex items-center justify-between">
                <span className="text-xs font-bold text-[#ecefe6]">{t.fgImgLabel}</span>
                <button
                  onClick={() => patchFg({ enabled: !effects.fg.enabled })}
                  className={`px-3 py-1 rounded-full text-[11px] font-bold cursor-pointer ${
                    effects.fg.enabled
                      ? "bg-[#b7f397] text-[#0e2d04]"
                      : "bg-[#2e3729] text-[#9aa494]"
                  }`}
                >
                  {effects.fg.enabled ? t.onLabel : t.offLabel}
                </button>
              </div>

              {effects.fg.imageDataUrl && (
                <div className="relative rounded-xl bg-[#121510] p-2 flex items-center justify-center">
                  <img src={effects.fg.imageDataUrl} alt="fg" className="max-h-24 object-contain" />
                  <button
                    onClick={() => {
                      if (transformTarget?.kind === "fg") onSetTransformTarget(null);
                      patchFg({ imageDataUrl: null, enabled: false });
                    }}
                    className="absolute top-1.5 right-1.5 w-6 h-6 rounded-full bg-black/60 text-[10px] text-white cursor-pointer"
                  >
                    ✕
                  </button>
                </div>
              )}

              <label className="block w-full py-2 text-center rounded-full bg-[#334c27] text-[#d8fac2] text-xs font-bold cursor-pointer hover:brightness-110">
                {effects.fg.imageDataUrl ? t.otherImg : t.pickSticker}
                <input type="file" accept="image/*" onChange={handlePickFgImage} className="hidden" />
              </label>
            </div>

            {effects.fg.imageDataUrl && (
              <div className="p-3.5 rounded-2xl bg-[#20261d] space-y-3 text-xs">
                <button
                  onClick={() =>
                    onSetTransformTarget(
                      transformTarget?.kind === "fg" ? null : { kind: "fg" }
                    )
                  }
                  className={`w-full py-2.5 rounded-full text-xs font-bold transition-all cursor-pointer ${
                    transformTarget?.kind === "fg"
                      ? "bg-[#b7f397] text-[#0e2d04]"
                      : "bg-[#2e3729] hover:bg-[#3a4634] text-[#ecefe6]"
                  }`}
                >
                  {transformTarget?.kind === "fg" ? t.finishTransform : t.freeTransformFg}
                </button>
                <p className="text-[11px] text-[#8d9687] leading-snug">{t.freeTransformHint}</p>

                <div>
                  <div className="flex justify-between mb-1">
                    <span className="text-[#9aa494]">{t.opacityLabel}</span>
                    <span className="text-[#b7f397] font-bold">{Math.round(effects.fg.opacity)}%</span>
                  </div>
                  <input
                    type="range"
                    min={10}
                    max={100}
                    value={effects.fg.opacity}
                    onChange={(e) => patchFg({ opacity: Number(e.target.value) })}
                    className="w-full m3-slider"
                  />
                </div>
              </div>
            )}
          </div>
        )}

        {/* ==================== TAB 3: PRESETS ==================== */}
        {tab === "presets" && (
          <div className="space-y-3">
            <div className="p-3.5 rounded-2xl bg-[#20261d] space-y-2">
              <span className="text-xs font-bold text-[#ecefe6]">{t.saveLookTitle}</span>
              <div className="flex gap-1.5">
                <input
                  type="text"
                  value={presetName}
                  onChange={(e) => setPresetName(e.target.value)}
                  placeholder={t.saveLookPlaceholder}
                  className="flex-1 bg-[#121510] rounded-full px-3.5 py-1.5 text-xs text-white outline-none"
                />
                <button
                  onClick={() => {
                    const clean = presetName.trim();
                    if (!clean) return;
                    onSavePreset(clean);
                    setPresetName("");
                  }}
                  className="px-4 py-1.5 rounded-full bg-[#b7f397] text-[#0e2d04] text-xs font-bold cursor-pointer"
                >
                  {t.saveBtn}
                </button>
              </div>
            </div>

            <div className="space-y-2">
              {presets.map((p) => (
                <div
                  key={p.id}
                  className="flex items-center justify-between gap-2 p-3 rounded-2xl bg-[#20261d]"
                >
                  <div className="min-w-0">
                    <div className="text-xs font-bold text-[#ecefe6] truncate">
                      {p.id === "builtin_clean"
                        ? t.builtinStandard
                        : p.id === "builtin_bokeh"
                        ? t.builtinBokeh
                        : p.id === "builtin_noir"
                        ? t.builtinNoir
                        : p.name}
                    </div>
                    <div className="text-[10px] text-[#8d9687]">
                      {p.effects?.bg?.mode === "blur"
                        ? t.presetBgBlur
                        : p.effects?.bg?.mode === "image"
                        ? t.presetBgImg
                        : t.presetBgNone}
                      {p.effects?.fg?.enabled ? t.presetOverlay : ""}
                    </div>
                  </div>
                  <div className="flex items-center gap-1.5 shrink-0">
                    <button
                      onClick={() => onApplyPreset(p)}
                      className="px-3 py-1.5 rounded-full bg-[#334c27] hover:bg-[#3f5e30] text-[#d6f9c0] text-[11px] font-bold cursor-pointer"
                    >
                      {t.applyBtn}
                    </button>
                    {!p.builtin && (
                      <button
                        onClick={() => onDeletePreset(p.id)}
                        className="w-7 h-7 rounded-full bg-[#2b2020] text-[#ffb4ab] text-xs cursor-pointer"
                        title={t.deletePresetTitle}
                      >
                        ✕
                      </button>
                    )}
                  </div>
                </div>
              ))}
            </div>
          </div>
        )}

        {/* ==================== TAB 4: DISCORD SOUNDBOARD FX ==================== */}
        {tab === "sound" && (
          <div className="space-y-3">
            <div className="p-3.5 rounded-2xl bg-[#20261d] space-y-2">
              <div className="flex items-center justify-between">
                <span className="text-xs font-bold text-[#ecefe6]">{t.soundboardTitle}</span>
                <button
                  onClick={() =>
                    onChangeEffects({ ...effects, soundFxEnabled: !effects.soundFxEnabled })
                  }
                  className={`px-3 py-1 rounded-full text-[11px] font-bold cursor-pointer ${
                    effects.soundFxEnabled
                      ? "bg-[#b7f397] text-[#0e2d04]"
                      : "bg-[#2e3729] text-[#9aa494]"
                  }`}
                >
                  {effects.soundFxEnabled ? t.activeLabel : t.offLabel}
                </button>
              </div>
              <p className="text-[11px] text-[#9aa494] leading-snug">{t.soundboardDesc}</p>
              {onInstallBdPlugin && (
                <button
                  onClick={onInstallBdPlugin}
                  className="w-full py-1.5 rounded-full bg-[#2d4724] hover:brightness-110 text-[#d8fac2] text-[11px] font-bold cursor-pointer"
                >
                  {bdPluginInstalled ? t.bdPluginUpdateBtn : t.bdPluginInstallBtn}
                </button>
              )}
              {lastDiscordSound && (
                <div className="px-3 py-1.5 rounded-xl bg-[#121510] text-[11px] text-[#b7f397]">
                  {t.lastDiscordSound} <b>{lastDiscordSound}</b>
                </div>
              )}
            </div>

            <div className="flex gap-1.5">
              <input
                type="text"
                value={newSoundName}
                onChange={(e) => setNewSoundName(e.target.value)}
                placeholder={t.soundNamePlaceholder}
                className="flex-1 bg-[#20261d] rounded-full px-3.5 py-2 text-xs text-white outline-none"
              />
              <button
                onClick={addSoundTrigger}
                className="px-4 py-2 rounded-full bg-[#334c27] text-[#d8fac2] text-xs font-bold cursor-pointer hover:brightness-110"
              >
                {t.addSoundBtn}
              </button>
            </div>

            <div className="space-y-2.5">
              {effects.soundTriggers.map((tr) => {
                const isEditing =
                  transformTarget?.kind === "sound" && transformTarget.id === tr.id;
                return (
                  <div
                    key={tr.id}
                    className={`p-3 rounded-2xl space-y-2.5 transition-all ${
                      isEditing ? "bg-[#263222] ring-1 ring-[#b7f397]/60" : "bg-[#20261d]"
                    }`}
                  >
                    <div className="flex items-center gap-1.5">
                      <input
                        type="text"
                        value={tr.soundName}
                        onChange={(e) => updateTrigger(tr.id, { soundName: e.target.value })}
                        className="flex-1 bg-[#121510] rounded-full px-3 py-1 text-xs font-bold text-[#ecefe6] outline-none min-w-0"
                      />
                      <button
                        onClick={() => testTrigger(tr.soundName)}
                        className="px-2.5 py-1 rounded-full bg-[#b7f397] text-[#0e2d04] text-[11px] font-bold cursor-pointer shrink-0"
                      >
                        {t.testBtn}
                      </button>
                      <button
                        onClick={() => removeSoundTrigger(tr.id)}
                        className="w-6 h-6 rounded-full bg-[#2b2020] text-[#ffb4ab] text-[10px] cursor-pointer shrink-0"
                      >
                        ✕
                      </button>
                    </div>

                    <div className="flex items-center gap-2.5">
                      {tr.imageDataUrl ? (
                        <img
                          src={tr.imageDataUrl}
                          alt={tr.soundName}
                          className="w-12 h-12 rounded-xl object-contain bg-[#121510] p-1 shrink-0"
                        />
                      ) : (
                        <div className="w-12 h-12 rounded-xl bg-[#121510] flex items-center justify-center text-[10px] text-[#7c8576] shrink-0">
                          {t.noneShort}
                        </div>
                      )}
                      <div className="flex-1 flex flex-col gap-1.5">
                        <div className="flex gap-1.5">
                          <label className="flex-1 py-1.5 text-center rounded-full bg-[#2e3729] hover:bg-[#3a4634] text-[#ecefe6] text-[11px] font-semibold cursor-pointer">
                            {tr.imageDataUrl ? t.changeBtn : t.imageBtn}
                            <input
                              type="file"
                              accept="image/*"
                              onChange={(e) => handlePickTriggerImg(tr.id, e)}
                              className="hidden"
                            />
                          </label>
                          {tr.imageDataUrl && (
                            <button
                              onClick={() =>
                                onSetTransformTarget(
                                  isEditing ? null : { kind: "sound", id: tr.id }
                                )
                              }
                              className={`px-2.5 py-1.5 rounded-full text-[11px] font-bold cursor-pointer ${
                                isEditing
                                  ? "bg-[#b7f397] text-[#0e2d04]"
                                  : "bg-[#334c27] text-[#d8fac2]"
                              }`}
                            >
                              {isEditing ? t.doneShort : t.sizeBtn}
                            </button>
                          )}
                        </div>

                        {/* Layer Toggle: Foreground vs Behind Person Background! */}
                        <div className="flex p-0.5 rounded-full bg-[#121510] text-[10px] font-bold">
                          <button
                            onClick={() => updateTrigger(tr.id, { layer: "fg" })}
                            className={`flex-1 py-1 rounded-full cursor-pointer ${
                              (tr.layer || "fg") === "fg"
                                ? "bg-[#2e3729] text-[#ecefe6]"
                                : "text-[#7c8576]"
                            }`}
                          >
                            {t.layerFg}
                          </button>
                          <button
                            onClick={() => updateTrigger(tr.id, { layer: "bg" })}
                            className={`flex-1 py-1 rounded-full cursor-pointer ${
                              tr.layer === "bg"
                                ? "bg-[#334c27] text-[#b7f397]"
                                : "text-[#7c8576]"
                            }`}
                          >
                            {t.layerBg}
                          </button>
                        </div>
                      </div>
                    </div>

                    {/* Animation Preset + Timing */}
                    <div className="grid grid-cols-2 gap-1.5 text-[10px]">
                      <select
                        value={tr.animation || "flash"}
                        onChange={(e) => updateTrigger(tr.id, { animation: e.target.value })}
                        className="bg-[#121510] text-[#ecefe6] font-semibold rounded-xl px-2.5 py-1.5 outline-none cursor-pointer col-span-2"
                      >
                        {ANIMATION_IDS.map((aid) => (
                          <option key={aid} value={aid}>
                            {t.animPrefix}{t.animations[aid] || aid}
                          </option>
                        ))}
                      </select>

                      <label className="flex items-center justify-between bg-[#121510] rounded-lg px-2 py-1 text-[#9aa494]">
                        <span>{t.holdMsLabel}</span>
                        <input
                          type="number"
                          min={50}
                          max={4000}
                          step={50}
                          value={tr.holdMs}
                          onChange={(e) =>
                            updateTrigger(tr.id, { holdMs: Number(e.target.value) || 350 })
                          }
                          className="w-12 bg-transparent text-right text-[#b7f397] font-bold outline-none"
                        />
                      </label>
                      <label className="flex items-center justify-between bg-[#121510] rounded-lg px-2 py-1 text-[#9aa494]">
                        <span>{t.fadeMsLabel}</span>
                        <input
                          type="number"
                          min={150}
                          max={5000}
                          step={100}
                          value={tr.fadeMs}
                          onChange={(e) =>
                            updateTrigger(tr.id, { fadeMs: Number(e.target.value) || 1000 })
                          }
                          className="w-12 bg-transparent text-right text-[#b7f397] font-bold outline-none"
                        />
                      </label>
                    </div>
                  </div>
                );
              })}
            </div>
          </div>
        )}
      </div>
    </div>
  );
}

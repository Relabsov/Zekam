package com.soubhagyajit.awa

import android.content.Context
import java.util.Locale

data class ZekamStrings(
    val langCode: String,
    val doubleTapWake: String,
    val cameraPermDesc: String,
    val allowBtn: String,
    val statusLive: String,
    val statusIdle: String,
    val startBtn: String,
    val stopBtn: String,
    val zoomLabel: String,
    val frontLabel: String,
    val backLabel: String,
    val lightLabel: String,
    val previewLabel: String,
    val screenLabel: String,
    val updateChip: String,
    val updateBadge: String,
    val updateTitle: String,
    val whatsNew: String,
    val downloadingApk: String,
    val updateNow: String,
    val later: String,
    val updateErrorPrefix: String,
    val debugChip: String,
    val debugTitle: String,
    val debugLinesCount: (Int) -> String,
    val debugPcHint: (String) -> String,
    val debugEmpty: String,
    val copyLogBtn: String,
    val logCopiedToast: String,
    val clearBtn: String,
    val closeBtn: String,
    val helpTitle: String,
    val helpUsb: String,
    val helpWifi: String,
    val helpOled: String,
    val gotItBtn: String
)

object ZekamI18n {
    private const val PREFS = "zekam_prefs"
    private const val KEY_LANG = "lang"

    fun loadLang(context: Context): String {
        val saved = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getString(KEY_LANG, null)
        if (saved == "ru" || saved == "en") return saved
        val sys = Locale.getDefault().language.lowercase()
        return if (sys == "ru" || sys == "uk" || sys == "be") "ru" else "en"
    }

    fun saveLang(context: Context, lang: String) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .edit()
            .putString(KEY_LANG, lang)
            .apply()
    }

    fun strings(lang: String): ZekamStrings = if (lang == "en") EN else RU

    private val RU = ZekamStrings(
        langCode = "RU",
        doubleTapWake = "Двойной тап — вернуть экран",
        cameraPermDesc = "Выдай доступ к камере для запуска.",
        allowBtn = "Разрешить",
        statusLive = "В эфире",
        statusIdle = "Ожидание",
        startBtn = "Запустить",
        stopBtn = "Остановить",
        zoomLabel = "Зум",
        frontLabel = "Фронт",
        backLabel = "Тыл",
        lightLabel = "Свет",
        previewLabel = "Превью",
        screenLabel = "Экран",
        updateChip = "↓ Обновить",
        updateBadge = "НОВОЕ ОБНОВЛЕНИЕ",
        updateTitle = "Вышло обновление Zekam!",
        whatsNew = "Что нового:",
        downloadingApk = "Скачивание APK...",
        updateNow = "↓ Обновить сейчас",
        later = "Позже",
        updateErrorPrefix = "Ошибка обновления: ",
        debugChip = "Лог",
        debugTitle = "Zekam Debug Лог",
        debugLinesCount = { "$it строк" },
        debugPcHint = { "Также доступно с ПК: http://$it:8080/debug" },
        debugEmpty = "Нажми «Запустить» чтобы собрать логи...",
        copyLogBtn = "Скопировать лог",
        logCopiedToast = "Лог скопирован!",
        clearBtn = "Очистить",
        closeBtn = "Закрыть",
        helpTitle = "Как подключить Zekam",
        helpUsb = "USB: Включи «Отладку по USB» в меню разработчика (7 тапов по «Номер сборки»), подключи кабель, нажми «Разрешить» и выбери телефон в Zekam на ПК.",
        helpWifi = "Wi-Fi: Подключи ПК и смартфон к одному роутеру и нажми «Запустить» — на ПК телефон найдётся сам.",
        helpOled = "OLED-экран: Кнопка «Экран» гасит дисплей для экономии батареи. Двойной тап вернёт интерфейс.",
        gotItBtn = "Понятно"
    )

    private val EN = ZekamStrings(
        langCode = "EN",
        doubleTapWake = "Double tap to wake screen",
        cameraPermDesc = "Grant camera access to start streaming.",
        allowBtn = "Allow",
        statusLive = "Live",
        statusIdle = "Idle",
        startBtn = "Start",
        stopBtn = "Stop",
        zoomLabel = "Zoom",
        frontLabel = "Front",
        backLabel = "Rear",
        lightLabel = "Flash",
        previewLabel = "Preview",
        screenLabel = "Dim",
        updateChip = "↓ Update",
        updateBadge = "NEW UPDATE",
        updateTitle = "Zekam update available!",
        whatsNew = "What's new:",
        downloadingApk = "Downloading APK...",
        updateNow = "↓ Update now",
        later = "Later",
        updateErrorPrefix = "Update error: ",
        debugChip = "Log",
        debugTitle = "Zekam Debug Log",
        debugLinesCount = { "$it lines" },
        debugPcHint = { "Also reachable from PC: http://$it:8080/debug" },
        debugEmpty = "Tap Start to collect diagnostics...",
        copyLogBtn = "Copy log",
        logCopiedToast = "Log copied!",
        clearBtn = "Clear",
        closeBtn = "Close",
        helpTitle = "How to connect Zekam",
        helpUsb = "USB: Enable USB Debugging in Developer Options (tap Build Number 7 times), plug in cable, tap Allow, and select your phone in Zekam on PC.",
        helpWifi = "Wi-Fi: Connect PC and phone to the same router and tap Start — your phone will be discovered automatically.",
        helpOled = "OLED Dim: Tap Dim to black out the screen and save battery while streaming. Double tap to wake.",
        gotItBtn = "Got it"
    )
}

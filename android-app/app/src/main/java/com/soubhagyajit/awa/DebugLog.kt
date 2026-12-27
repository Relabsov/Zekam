package com.soubhagyajit.awa

import android.media.MediaCodecList
import android.media.MediaFormat
import android.os.Build
import android.util.Log
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.concurrent.atomic.AtomicBoolean

object DebugLog {
    private const val MAX_LINES = 240
    private val lock = Any()
    private val buffer = ArrayDeque<String>(MAX_LINES)
    private val _lines = MutableStateFlow<List<String>>(emptyList())
    val lines: StateFlow<List<String>> = _lines.asStateFlow()

    private val headerLogged = AtomicBoolean(false)
    private val timeFmt = SimpleDateFormat("HH:mm:ss.SSS", Locale.US)

    fun log(tag: String, msg: String) {
        Log.d("ZEKAM_DBG", "[$tag] $msg")
        val ts = synchronized(timeFmt) { timeFmt.format(Date()) }
        val line = "$ts [$tag] $msg"
        synchronized(lock) {
            if (buffer.size >= MAX_LINES) buffer.removeFirst()
            buffer.addLast(line)
            _lines.value = buffer.toList()
        }
    }

    fun clear() {
        synchronized(lock) {
            buffer.clear()
            _lines.value = emptyList()
        }
        headerLogged.set(false)
        ensureDeviceHeader()
    }

    fun ensureDeviceHeader() {
        if (!headerLogged.compareAndSet(false, true)) return
        val soc = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) Build.SOC_MODEL else "n/a"
        log(
            "SYS",
            "Device=${Build.MANUFACTURER} ${Build.MODEL} (${Build.DEVICE}) | HW=${Build.HARDWARE} | SoC=$soc | Android=${Build.VERSION.RELEASE} (SDK ${Build.VERSION.SDK_INT})"
        )
        runCatching {
            val list = MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos
            val encoders = list.filter { info ->
                info.isEncoder && info.supportedTypes.any { it.equals(MediaFormat.MIMETYPE_VIDEO_AVC, true) }
            }.map { info ->
                val hw = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                    if (info.isHardwareAccelerated) "HW" else "SW"
                } else "?"
                "${info.name}($hw)"
            }
            log("SYS", "AVC Encoders=${encoders.joinToString(", ")}")
        }.onFailure {
            log("SYS", "AVC Encoders list failed: ${it.message}")
        }
    }

    fun hexPrefix(bytes: ByteArray, max: Int = 12): String {
        val n = minOf(bytes.size, max)
        val sb = StringBuilder(n * 3)
        for (i in 0 until n) {
            if (i > 0) sb.append(' ')
            sb.append(String.format(Locale.US, "%02X", bytes[i].toInt() and 0xFF))
        }
        return sb.toString()
    }

    fun exportFullText(): String {
        ensureDeviceHeader()
        val snap = synchronized(lock) { buffer.toList() }
        return buildString {
            appendLine("=== ZEKAM DEBUG LOG ===")
            for (l in snap) appendLine(l)
        }
    }
}

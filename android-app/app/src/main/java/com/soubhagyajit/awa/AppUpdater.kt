package com.soubhagyajit.awa

import android.content.Context
import android.content.Intent
import androidx.core.content.FileProvider
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import java.io.File
import java.io.FileOutputStream
import java.net.HttpURLConnection
import java.net.URL

object AppUpdater {

    private val MANIFEST_URLS = listOf(
        "https://zekam.relabsov.ru/version.json",
        "https://zekam.pages.dev/version.json"
    )

    private val json = Json { ignoreUnknownKeys = true }

    @Serializable
    data class RemoteManifest(
        val apkBuild: Int = 0,
        val notes: String = "",
        val apkUrl: String = "",
        val apkDebugUrl: String = ""
    )

    data class AvailableUpdate(
        val remoteBuild: Int,
        val notes: String,
        val downloadUrl: String
    )

    suspend fun checkForUpdate(): AvailableUpdate? = withContext(Dispatchers.IO) {
        val ts = System.currentTimeMillis() / 1000L
        for (base in MANIFEST_URLS) {
            runCatching {
                val conn = (URL("$base?t=$ts").openConnection() as HttpURLConnection).apply {
                    connectTimeout = 5000
                    readTimeout = 5000
                    setRequestProperty("Cache-Control", "no-cache")
                }
                if (conn.responseCode == 200) {
                    val body = conn.inputStream.bufferedReader().use { it.readText() }
                    val m = json.decodeFromString<RemoteManifest>(body)
                    val targetUrl = if (BuildConfig.ZEKAM_DEBUG && m.apkDebugUrl.isNotBlank()) {
                        m.apkDebugUrl
                    } else {
                        m.apkUrl
                    }
                    if (m.apkBuild > BuildConfig.VERSION_CODE && targetUrl.isNotBlank()) {
                        return@withContext AvailableUpdate(
                            remoteBuild = m.apkBuild,
                            notes = m.notes,
                            downloadUrl = targetUrl
                        )
                    }
                    return@withContext null
                }
            }
        }
        null
    }

    suspend fun downloadAndInstall(
        context: Context,
        url: String,
        onProgress: (Int) -> Unit
    ): Result<Unit> = withContext(Dispatchers.IO) {
        runCatching {
            onProgress(2)
            val conn = (URL(url).openConnection() as HttpURLConnection).apply {
                connectTimeout = 10000
                readTimeout = 30000
                instanceFollowRedirects = true
                setRequestProperty("Cache-Control", "no-cache")
            }
            if (conn.responseCode !in 200..299) {
                error("HTTP ${conn.responseCode}")
            }
            val total = conn.contentLengthLong.takeIf { it > 0 } ?: 2_600_000L
            val outFile = File(context.cacheDir, "zekam_update.apk")
            conn.inputStream.use { input ->
                FileOutputStream(outFile).use { out ->
                    val buf = ByteArray(16 * 1024)
                    var readTotal = 0L
                    while (true) {
                        val n = input.read(buf)
                        if (n <= 0) break
                        out.write(buf, 0, n)
                        readTotal += n
                        onProgress(((readTotal * 98) / total).toInt().coerceIn(5, 99))
                    }
                    out.flush()
                }
            }
            if (outFile.length() < 500_000L) {
                outFile.delete()
                error("APK файл повреждён")
            }
            onProgress(100)

            val uri = FileProvider.getUriForFile(
                context,
                "${context.packageName}.fileprovider",
                outFile
            )
            val intent = Intent(Intent.ACTION_VIEW).apply {
                setDataAndType(uri, "application/vnd.android.package-archive")
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_GRANT_READ_URI_PERMISSION)
            }
            context.startActivity(intent)
        }
    }
}

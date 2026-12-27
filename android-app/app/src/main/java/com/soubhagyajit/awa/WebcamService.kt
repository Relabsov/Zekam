package com.soubhagyajit.awa

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.wifi.WifiManager
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import androidx.core.app.NotificationCompat
import androidx.lifecycle.LifecycleService
import androidx.lifecycle.lifecycleScope
import com.soubhagyajit.awa.viewModel.CameraViewModel
import kotlinx.coroutines.launch

class WebcamService : LifecycleService() {

    private var wakeLock: PowerManager.WakeLock? = null
    private var wifiLock: WifiManager.WifiLock? = null
    var camView: CameraViewModel? = null
        private set

    override fun onCreate() {
        super.onCreate()

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val channel = NotificationChannel(
                "zekam_channel",
                "Zekam",
                NotificationManager.IMPORTANCE_LOW
            )
            val manager = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
            manager.createNotificationChannel(channel)
        }

        val powerManager = getSystemService(Context.POWER_SERVICE) as PowerManager
        wakeLock = powerManager.newWakeLock(
            PowerManager.PARTIAL_WAKE_LOCK,
            "Zekam::StreamWakeLock"
        )
        wakeLock?.acquire(8 * 60 * 60 * 1000L)

        // CRITICAL FOR XIAOMI HYPEROS / MEDIATEK WI-FI:
        // Disables Wi-Fi power-save / DTIM sleep that causes 500-1000ms periodic freezes!
        runCatching {
            val wm = applicationContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager
            val lockMode = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                WifiManager.WIFI_MODE_FULL_LOW_LATENCY
            } else {
                @Suppress("DEPRECATION")
                WifiManager.WIFI_MODE_FULL_HIGH_PERF
            }
            wifiLock = wm?.createWifiLock(lockMode, "Zekam::LowLatencyWifi")?.apply {
                setReferenceCounted(false)
                acquire()
            }
            DebugLog.log("NET", "WifiLock acquired (mode=$lockMode, held=${wifiLock?.isHeld})")
        }.onFailure {
            DebugLog.log("NET", "WifiLock failed: ${it.message}")
        }

        camView = CameraViewModel().also {
            it.initialize(this)
        }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        super.onStartCommand(intent, flags, startId)

        if (intent?.action == ACTION_STOP) {
            stopSelf()
            return START_NOT_STICKY
        }

        val openPending = PendingIntent.getActivity(
            this,
            0,
            Intent(this, MainActivity::class.java),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )

        val stopPending = PendingIntent.getService(
            this,
            1,
            Intent(this, WebcamService::class.java).apply { action = ACTION_STOP },
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )

        val notification = NotificationCompat.Builder(this, "zekam_channel")
            .setContentTitle("Zekam в эфире")
            .setContentText("Трансляция работает даже при выключенном экране")
            .setSmallIcon(android.R.drawable.ic_menu_camera)
            .setContentIntent(openPending)
            .addAction(android.R.drawable.ic_media_pause, "Стоп", stopPending)
            .setOngoing(true)
            .build()

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            startForeground(1, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_CAMERA)
        } else {
            startForeground(1, notification)
        }

        lifecycleScope.launch {
            camView?.startStreaming()
        }

        return START_STICKY
    }

    override fun onDestroy() {
        camView?.shutdownAll()
        camView = null
        wifiLock?.let { runCatching { if (it.isHeld) it.release() } }
        wifiLock = null
        wakeLock?.let { if (it.isHeld) it.release() }
        super.onDestroy()
    }

    override fun onBind(intent: Intent): IBinder? {
        super.onBind(intent)
        return null
    }

    companion object {
        const val ACTION_STOP = "ru.relabsov.zekam.STOP"
    }
}

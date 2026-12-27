package com.soubhagyajit.awa.viewModel

import android.content.Context
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraManager
import android.util.Log
import android.util.Size
import com.soubhagyajit.awa.camera.Camera2H264Engine
import com.soubhagyajit.awa.camera.LensInfo
import com.soubhagyajit.awa.server.VideoStreamServer
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import java.net.Inet4Address
import java.net.NetworkInterface
import java.util.concurrent.atomic.AtomicInteger

class CameraViewModel {

    enum class StreamResolution(val key: String, val label: String, val size: Size) {
        P720("1280x720", "720p", Size(1280, 720)),
        P1080("1920x1080", "1080p", Size(1920, 1080));

        companion object {
            fun fromKey(k: String): StreamResolution? = entries.find { it.key == k }
        }
    }

    data class CameraSettings(
        val isStreaming: Boolean = false,
        val resolution: StreamResolution = StreamResolution.P1080,
        val fps: Int = 60,
        val actualFps: Int = 60,
        val activeCameraId: String = "0",
        val activeLensId: String = "main",
        val facing: String = "back",
        val lenses: List<LensInfo> = emptyList(),
        val exposureIndex: Int = 0,
        val exposureRange: IntRange = -4..4,
        val hasFlashUnit: Boolean = true,
        val isFlashEnabled: Boolean = false,
        val zoom: Float = 1.0f,
        val zoomMin: Float = 0.6f,
        val zoomMax: Float = 10.0f,
        val connectedClients: Int = 0
    )

    companion object {
        private val _sharedState = MutableStateFlow(CameraSettings())
        val sharedState: StateFlow<CameraSettings> = _sharedState.asStateFlow()

        @Volatile
        var activeInstance: CameraViewModel? = null

        fun previewDiscovery(context: Context) {
            if (_sharedState.value.lenses.isNotEmpty()) return
            runCatching {
                val eng = Camera2H264Engine(context.applicationContext, { _, _, _ -> }, {})
                val d = eng.discoverCameras()
                _sharedState.value = _sharedState.value.copy(
                    activeCameraId = d.primaryBackId,
                    zoomMin = d.zoomMin,
                    zoomMax = d.zoomMax,
                    lenses = d.lenses
                )
            }
        }

        fun requestKeyframeForLocalPreview(): ByteArray? {
            return activeInstance?.requestPreviewKeyframe()
        }

        suspend fun selectLensEverywhere(lens: LensInfo) {
            val inst = activeInstance
            if (inst != null) {
                inst.applyRemoteUpdate(VideoStreamServer.SettingsUpdateRequest(lens_id = lens.id))
            } else {
                _sharedState.value = _sharedState.value.copy(
                    activeCameraId = lens.cameraId,
                    activeLensId = lens.id,
                    facing = lens.facing,
                    zoom = lens.zoom
                )
            }
        }

        suspend fun updateConfigEverywhere(
            res: StreamResolution? = null,
            fps: Int? = null,
            zoom: Float? = null,
            toggleFacing: Boolean = false,
            toggleTorch: Boolean = false
        ) {
            val inst = activeInstance
            val cur = _sharedState.value
            if (inst != null) {
                inst.applyRemoteUpdate(
                    VideoStreamServer.SettingsUpdateRequest(
                        resolution_str = res?.key,
                        fps = fps,
                        zoom = zoom,
                        switchCamera = if (toggleFacing) true else null,
                        flash = if (toggleTorch) !cur.isFlashEnabled else null
                    )
                )
            } else {
                var next = cur
                if (res != null) next = next.copy(resolution = res)
                if (fps != null) next = next.copy(fps = fps, actualFps = fps)
                if (zoom != null) next = next.copy(zoom = zoom.coerceIn(cur.zoomMin, cur.zoomMax))
                if (toggleTorch) next = next.copy(isFlashEnabled = !cur.isFlashEnabled)
                if (toggleFacing) {
                    val wantFacing = if (cur.facing == "back") "front" else "back"
                    val target = cur.lenses.firstOrNull { it.facing == wantFacing && it.zoom == 1.0f }
                        ?: cur.lenses.firstOrNull { it.facing == wantFacing }
                    if (target != null) {
                        next = next.copy(
                            activeCameraId = target.cameraId,
                            activeLensId = target.id,
                            facing = target.facing,
                            zoom = target.zoom
                        )
                    }
                }
                _sharedState.value = next
            }
        }

        fun getDeviceIps(): List<Pair<String, String>> {
            val result = mutableListOf<Pair<String, String>>()
            runCatching {
                val interfaces = NetworkInterface.getNetworkInterfaces() ?: return emptyList()
                for (nif in interfaces) {
                    if (!nif.isUp || nif.isLoopback) continue
                    for (addr in nif.inetAddresses) {
                        if (addr is Inet4Address && !addr.isLoopbackAddress) {
                            val ip = addr.hostAddress ?: continue
                            val tag = when {
                                ip.startsWith("100.") -> "Tailscale"
                                nif.name.startsWith("wlan") || nif.name.startsWith("ap") -> "Wi-Fi"
                                nif.name.startsWith("rndis") || nif.name.startsWith("usb") -> "USB"
                                else -> null
                            }
                            if (tag != null) result.add(tag to ip)
                        }
                    }
                }
            }
            return result
        }
    }

    private var appContext: Context? = null
    private var h264Engine: Camera2H264Engine? = null
    private val clientCount = AtomicInteger(0)
    private val pipelineMutex = Mutex()
    private var primaryBackId = "0"
    private var physicalUwId: String? = null
    private var physicalUwFactor: Float = 0.6f
    private var physicalTeleId: String? = null
    private var physicalTeleFactor: Float = 3.0f
    private var backZoomMin: Float = 0.6f
    private var backZoomMax: Float = 10.0f
    private var fallbackPublicBackId = "0"

    private fun updateState(transform: (CameraSettings) -> CameraSettings): CameraSettings {
        val next = transform(_sharedState.value)
        _sharedState.value = next
        return next
    }

    private fun toSensorZoom(camId: String, logicalZoom: Float): Float {
        return when {
            physicalUwId != null && camId == physicalUwId ->
                (logicalZoom / physicalUwFactor).coerceAtLeast(1.0f)
            physicalTeleId != null && camId == physicalTeleId ->
                (logicalZoom / physicalTeleFactor).coerceAtLeast(1.0f)
            else -> logicalZoom.coerceAtLeast(0.5f)
        }
    }

    fun initialize(context: Context) {
        appContext = context.applicationContext
        activeInstance = this

        val engine = Camera2H264Engine(
            context = context.applicationContext,
            onPacket = { data, isConfig, isKey ->
                VideoStreamServer.publishH264(data, isConfig, isKey)
            },
            onActualFpsChanged = { realFps ->
                updateState { it.copy(actualFps = realFps) }
            }
        )
        h264Engine = engine

        val disc = engine.discoverCameras()
        primaryBackId = disc.primaryBackId
        physicalUwId = disc.physicalUwId
        physicalUwFactor = disc.physicalUwFactor
        physicalTeleId = disc.physicalTeleId
        physicalTeleFactor = disc.physicalTeleFactor
        backZoomMin = disc.zoomMin
        backZoomMax = disc.zoomMax
        fallbackPublicBackId = "0"

        val cur = _sharedState.value
        val activeCam = if (cur.lenses.isEmpty()) disc.primaryBackId else cur.activeCameraId
        updateState {
            it.copy(
                activeCameraId = activeCam,
                lenses = disc.lenses,
                zoomMin = if (cur.facing == "back") backZoomMin else 1.0f,
                zoomMax = if (cur.facing == "back") backZoomMax else it.zoomMax
            )
        }
        refreshCapsForCamera(activeCam, cur.facing)

        VideoStreamServer.onH264ClientConnected = {
            h264Engine?.requestSyncFrame()
            h264Engine?.latestConfigPacket
        }
        VideoStreamServer.onUserConnected = {
            updateState { it.copy(connectedClients = clientCount.incrementAndGet()) }
        }
        VideoStreamServer.onUserDisconnected = {
            updateState { it.copy(connectedClients = clientCount.updateAndGet { c -> (c - 1).coerceAtLeast(0) }) }
        }

        VideoStreamServer.featuresProvider = {
            val s = _sharedState.value
            VideoStreamServer.FeaturesResponse(
                resolutions = StreamResolution.entries.map { it.key },
                exposure_lower = s.exposureRange.first,
                exposure_upper = s.exposureRange.last,
                has_zoom = s.zoomMax > s.zoomMin,
                zoom_min = s.zoomMin,
                zoom_max = s.zoomMax,
                lenses = s.lenses
            )
        }

        VideoStreamServer.settingsProvider = {
            val s = _sharedState.value
            VideoStreamServer.SettingsResponse(
                camera = s.facing,
                active_lens_id = s.activeLensId,
                resolution_str = s.resolution.key,
                zoom = s.zoom,
                zoom_min = s.zoomMin,
                zoom_max = s.zoomMax,
                exposure_index = s.exposureIndex,
                flash = s.isFlashEnabled,
                has_flash_unit = s.hasFlashUnit,
                fps = s.actualFps
            )
        }

        VideoStreamServer.onSettingsUpdated = { req -> applyRemoteUpdate(req) }
        VideoStreamServer.start(8080)
    }

    fun requestPreviewKeyframe(): ByteArray? {
        h264Engine?.requestSyncFrame()
        return h264Engine?.latestConfigPacket
    }

    private fun refreshCapsForCamera(camId: String, facing: String) {
        val ctx = appContext ?: return
        runCatching {
            val mgr = ctx.getSystemService(Context.CAMERA_SERVICE) as CameraManager
            val chars = mgr.getCameraCharacteristics(camId)
            val flash = chars.get(CameraCharacteristics.FLASH_INFO_AVAILABLE) ?: false
            val expRange = chars.get(CameraCharacteristics.CONTROL_AE_COMPENSATION_RANGE)
            val zr = h264Engine?.getZoomRangeFor(camId)
            updateState {
                it.copy(
                    hasFlashUnit = flash,
                    exposureRange = if (expRange != null) expRange.lower..expRange.upper else -4..4,
                    zoomMin = if (facing == "back") backZoomMin else (zr?.lower ?: 1.0f),
                    zoomMax = if (facing == "back") backZoomMax else (zr?.upper ?: 4.0f).coerceAtMost(10.0f)
                )
            }
        }
    }

    suspend fun startStreaming() {
        pipelineMutex.withLock {
            if (_sharedState.value.isStreaming) return
            updateState { it.copy(isStreaming = true) }
            startEngineInternal()
        }
    }

    suspend fun stopStreaming() {
        pipelineMutex.withLock {
            withContext(Dispatchers.IO) { h264Engine?.stop() }
            updateState { it.copy(isStreaming = false, isFlashEnabled = false) }
        }
    }

    suspend fun applyRemoteUpdate(update: VideoStreamServer.SettingsUpdateRequest): Result<Unit> {
        val prev = _sharedState.value

        var targetLens: LensInfo? = when {
            update.lens_id != null -> prev.lenses.firstOrNull { it.id == update.lens_id }
            update.switchCamera == true -> {
                val wantFacing = if (prev.facing == "back") "front" else "back"
                prev.lenses.firstOrNull { it.facing == wantFacing && it.zoom == 1.0f }
                    ?: prev.lenses.firstOrNull { it.facing == wantFacing }
            }
            update.camera != null && update.camera != prev.facing -> {
                prev.lenses.firstOrNull { it.facing == update.camera && it.zoom == 1.0f }
                    ?: prev.lenses.firstOrNull { it.facing == update.camera }
            }
            else -> null
        }

        val desiredFacing = targetLens?.facing ?: prev.facing
        val desiredZoom = (update.zoom ?: targetLens?.zoom ?: prev.zoom)
            .coerceIn(if (desiredFacing == "back") backZoomMin else prev.zoomMin, if (desiredFacing == "back") backZoomMax else prev.zoomMax)

        // Seamless automatic physical Ultrawide <-> Main <-> Telephoto handoff during continuous zoom!
        var desiredCamId = targetLens?.cameraId ?: prev.activeCameraId
        if (desiredFacing == "back" && targetLens == null && update.zoom != null) {
            desiredCamId = when {
                physicalUwId != null && desiredZoom < 0.98f -> physicalUwId!!
                physicalTeleId != null && desiredZoom >= (physicalTeleFactor - 0.05f) -> physicalTeleId!!
                else -> primaryBackId
            }
        }

        val switchingPhysicalCam = desiredCamId != prev.activeCameraId
        val hsActive = h264Engine?.isCurrentlyHighSpeed() == true
        val crossingLogicalUw = (physicalUwId == null && desiredFacing == "back") && (
            (hsActive && desiredZoom < 0.99f) ||
                (!hsActive && prev.fps >= 50 && prev.zoom < 0.99f && desiredZoom >= 0.99f)
            )

        val needCameraSwap = switchingPhysicalCam || crossingLogicalUw ||
            update.resolution_str != null || update.fps != null

        if (!needCameraSwap) {
            if (targetLens != null) {
                val z = targetLens.zoom.coerceIn(prev.zoomMin, prev.zoomMax)
                updateState { it.copy(activeLensId = targetLens.id, facing = targetLens.facing, zoom = z) }
                if (prev.isStreaming) h264Engine?.setZoom(toSensorZoom(prev.activeCameraId, z))
            }
            update.zoom?.let {
                val matchingLens = prev.lenses.firstOrNull { l ->
                    l.facing == prev.facing && kotlin.math.abs(l.zoom - desiredZoom) < 0.08f
                }
                updateState {
                    it.copy(zoom = desiredZoom, activeLensId = matchingLens?.id ?: it.activeLensId)
                }
                if (prev.isStreaming) h264Engine?.setZoom(toSensorZoom(prev.activeCameraId, desiredZoom))
            }
            update.flash?.let { en ->
                updateState { it.copy(isFlashEnabled = en) }
                if (prev.isStreaming) h264Engine?.setFlash(en)
            }
            update.exposure_index?.let { ex ->
                val clamped = ex.coerceIn(prev.exposureRange.first, prev.exposureRange.last)
                updateState { it.copy(exposureIndex = clamped) }
                if (prev.isStreaming) h264Engine?.setExposure(clamped)
            }
            return Result.success(Unit)
        }

        return pipelineMutex.withLock {
            try {
                val cur = _sharedState.value
                var nextRes = cur.resolution
                var nextFps = cur.fps
                var nextCamId = desiredCamId
                var nextFacing = desiredFacing
                var nextZoom = desiredZoom
                var nextLensId = targetLens?.id ?: cur.lenses.firstOrNull {
                    it.facing == nextFacing && kotlin.math.abs(it.zoom - nextZoom) < 0.08f
                }?.id ?: if (nextCamId == physicalUwId) "uw" else cur.activeLensId

                update.resolution_str?.let { StreamResolution.fromKey(it)?.let { r -> nextRes = r } }
                update.fps?.let { f -> nextFps = if (f >= 50) 60 else 30 }

                if (nextCamId != cur.activeCameraId) {
                    refreshCapsForCamera(nextCamId, nextFacing)
                }

                val fresh = _sharedState.value
                updateState {
                    it.copy(
                        resolution = nextRes,
                        fps = nextFps,
                        activeCameraId = nextCamId,
                        activeLensId = nextLensId,
                        facing = nextFacing,
                        zoom = nextZoom.coerceIn(fresh.zoomMin, fresh.zoomMax)
                    )
                }

                if (cur.isStreaming) {
                    // NOTE: Do NOT call stop() here! Camera2H264Engine.start() reuses the live MediaCodec
                    // + inputSurface when (width, height, fps) stay the same (~200ms zero-stall swap!).
                    startEngineInternal()
                }

                update.flash?.let { en ->
                    updateState { it.copy(isFlashEnabled = en) }
                    if (cur.isStreaming) h264Engine?.setFlash(en)
                }
                Result.success(Unit)
            } catch (e: Exception) {
                Log.e("ZEKAM", "Reconfig error", e)
                Result.failure(e)
            }
        }
    }

    private suspend fun startEngineInternal() {
        val s = _sharedState.value
        val sensorZoom = toSensorZoom(s.activeCameraId, s.zoom)
        withContext(Dispatchers.IO) {
            h264Engine?.start(
                cameraId = s.activeCameraId,
                fallbackCameraId = fallbackPublicBackId,
                width = s.resolution.size.width,
                height = s.resolution.size.height,
                requestedFps = s.fps,
                flash = s.isFlashEnabled,
                zoom = sensorZoom,
                exposure = s.exposureIndex
            )
        }
    }

    fun shutdownAll() {
        h264Engine?.releaseThread()
        h264Engine = null
        VideoStreamServer.stop()
        updateState { it.copy(isStreaming = false, isFlashEnabled = false, connectedClients = 0) }
        if (activeInstance === this) activeInstance = null
    }
}

package com.soubhagyajit.awa.camera

import android.annotation.SuppressLint
import android.content.Context
import android.hardware.camera2.*
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaFormat
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.HandlerThread
import android.util.Log
import android.util.Range
import android.util.Size
import android.view.Surface
import com.soubhagyajit.awa.DebugLog
import kotlinx.serialization.Serializable
import java.nio.ByteBuffer
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import kotlin.math.roundToInt

@Serializable
data class LensInfo(
    val id: String,
    val label: String,
    val cameraId: String,
    val zoom: Float,
    val facing: String // "back" or "front"
)

/**
 * Native Camera2 + Hardware MediaCodec H.264 Annex-B engine for Zekam.
 * - Keeps MediaCodec + inputSurface ALIVE across lens switches at the same (width, height, fps)
 *   for ~200ms zero-stall camera switching (e.g. 1x <-> 0.6x physical ultrawide at 60 FPS!).
 * - Awaits CameraDevice.onClosed cleanly before opening the next physical sensor.
 * - True 60 FPS on OnePlus/OPLUS/Qualcomm via CameraConstrainedHighSpeedCaptureSession [120,120] + max-fps-to-encoder=60.
 */
class Camera2H264Engine(
    private val context: Context,
    private val onPacket: (data: ByteArray, isConfig: Boolean, isKeyFrame: Boolean) -> Unit,
    private val onActualFpsChanged: (Int) -> Unit
) {
    companion object {
        private const val TAG = "ZEKAM_CAM"
    }

    private val cameraManager = context.getSystemService(Context.CAMERA_SERVICE) as CameraManager
    private var bgThread: HandlerThread? = null
    private var bgHandler: Handler? = null

    private var cameraDevice: CameraDevice? = null
    private var cameraClosedLatch: CountDownLatch? = null
    private var captureSession: CameraCaptureSession? = null
    private var previewBuilder: CaptureRequest.Builder? = null
    private var mediaCodec: MediaCodec? = null
    private var inputSurface: Surface? = null

    private var codecWidth: Int = 0
    private var codecHeight: Int = 0
    private var codecFps: Int = 0

    private val running = AtomicBoolean(false)
    private val isHighSpeed = AtomicBoolean(false)
    private val highSpeedBroken = AtomicBoolean(false)
    // 0 = full low-latency HW, 1 = universal safe HW format (no low-latency/max-fps keys), 2 = software c2.android.avc.encoder
    private val codecFallbackTier = AtomicInteger(0)
    private val sessionSeq = AtomicInteger(0)
    private val encodedFramesTotal = AtomicInteger(0)
    private val cam2CapturedTotal = AtomicInteger(0)

    private var activeCameraId: String = "0"
    private var activeWidth: Int = 1920
    private var activeHeight: Int = 1080
    private var activeRequestedFps: Int = 60
    private var activeFpsRange: Range<Int> = Range(30, 30)
    private var activeZoomMin: Float = 1.0f
    private var activeZoomMax: Float = 10.0f
    private var flashEnabled: Boolean = false
    private var zoomRatio: Float = 1.0f
    private var exposureIndex: Int = 0

    @Volatile
    var latestConfigPacket: ByteArray? = null
        private set

    private val encodedFramesWindow = AtomicInteger(0)
    private var fpsWindowStartNs = 0L
    private var lastEncFrameNs = 0L
    private var maxEncGapMs = 0L
    private var lastCam2FrameNs = 0L
    @Volatile private var maxCam2GapMs = 0L

    data class DiscoveryResult(
        val primaryBackId: String,
        val physicalUwId: String?,
        val physicalUwFactor: Float,
        val physicalTeleId: String?,
        val physicalTeleFactor: Float,
        val frontId: String?,
        val zoomMin: Float,
        val zoomMax: Float,
        val lenses: List<LensInfo>
    )

    fun isCurrentlyHighSpeed(): Boolean = isHighSpeed.get()

    /**
     * Universally discovers all usable camera modules (including physical Ultrawide/Telephoto IDs).
     */
    fun discoverCameras(): DiscoveryResult {
        DebugLog.ensureDeviceHeader()
        val publicIds = runCatching { cameraManager.cameraIdList.toList() }.getOrDefault(emptyList())
        val allCandidateIds = linkedSetOf<String>()
        allCandidateIds.addAll(publicIds)
        for (extra in listOf("2", "3", "4", "5", "6")) {
            val ok = runCatching {
                cameraManager.getCameraCharacteristics(extra)
                true
            }.getOrDefault(false)
            if (ok) allCandidateIds.add(extra)
        }

        DebugLog.log("CAM", "Public IDs=$publicIds | All readable IDs=$allCandidateIds")

        var primaryBackId = publicIds.firstOrNull { isFacing(it, CameraMetadata.LENS_FACING_BACK) } ?: "0"
        val frontId = publicIds.firstOrNull { isFacing(it, CameraMetadata.LENS_FACING_FRONT) }
            ?: allCandidateIds.firstOrNull { isFacing(it, CameraMetadata.LENS_FACING_FRONT) }

        var bestBackZoomRange = getZoomRangeFor(primaryBackId)
        var bestPhysicalCount = getPhysicalIdsCount(primaryBackId)

        val publicBackIds = publicIds.filter { isFacing(it, CameraMetadata.LENS_FACING_BACK) }
        val backIds = allCandidateIds.filter { isFacing(it, CameraMetadata.LENS_FACING_BACK) }
        for (id in backIds) {
            val zr = getZoomRangeFor(id)
            val physCount = getPhysicalIdsCount(id)
            val stdFps = runCatching {
                cameraManager.getCameraCharacteristics(id)
                    .get(CameraCharacteristics.CONTROL_AE_AVAILABLE_TARGET_FPS_RANGES)?.toList()
            }.getOrNull()
            DebugLog.log(
                "CAM",
                "Back cam id=$id (public=${id in publicIds}) phys=$physCount zoom=[${zr.lower}..${zr.upper}] focal=${"%.3f".format(getFocalFactor(id))} fps=$stdFps"
            )
            // CRITICAL FOR XIAOMI / HYPEROS: primaryBackId MUST stay in publicBackIds!
            // Hidden vendor IDs (e.g. "2".."6") often fail or output black frames on 3rd-party apps.
            if (id in publicBackIds && (physCount > bestPhysicalCount ||
                (physCount == bestPhysicalCount && zr.lower < bestBackZoomRange.lower))
            ) {
                primaryBackId = id
                bestBackZoomRange = zr
                bestPhysicalCount = physCount
            }
        }

        val mainFactor = getFocalFactor(primaryBackId).coerceAtLeast(0.01f)
        var physicalUwId: String? = null
        var physicalUwFactor = 0.6f
        var physicalUwLabel = "0.6×"
        var physicalTeleId: String? = null
        var physicalTeleMult = 3

        // If primaryBackId already natively supports ultrawide zoom (<0.95x, e.g. Xiaomi 14T id=0 [0.6..10.0]),
        // do NOT bind hidden (public=false) vendor IDs that HyperOS blocks for 3rd-party apps!
        val candidateAuxIds = if (bestBackZoomRange.lower < 0.95f) publicBackIds else backIds

        for (id in candidateAuxIds) {
            if (id == primaryBackId) continue
            if (getPhysicalIdsCount(id) > 1) continue
            val f = getFocalFactor(id)
            if (f <= 0f) continue
            val ratio = f / mainFactor
            if (ratio < 0.80f && physicalUwId == null) {
                physicalUwId = id
                val rounded = ((ratio * 10f).roundToInt() / 10f).coerceIn(0.5f, 0.8f)
                physicalUwFactor = rounded
                physicalUwLabel = "${rounded}×"
            } else if (ratio > 1.75f && physicalTeleId == null) {
                physicalTeleId = id
                physicalTeleMult = ratio.roundToInt().coerceIn(2, 10)
            }
        }

        val zoomMin = when {
            physicalUwId != null -> physicalUwFactor
            bestBackZoomRange.lower < 0.95f -> bestBackZoomRange.lower
            else -> 1.0f
        }
        val zoomMax = bestBackZoomRange.upper.coerceAtMost(10.0f)

        val lenses = mutableListOf<LensInfo>()

        if (physicalUwId != null) {
            lenses.add(LensInfo("uw", physicalUwLabel, physicalUwId, physicalUwFactor, "back"))
        } else if (zoomMin < 0.95f) {
            val rounded = ((zoomMin * 10f).roundToInt() / 10f)
            lenses.add(LensInfo("uw", "${rounded}×", primaryBackId, rounded, "back"))
        }

        lenses.add(LensInfo("main", "1×", primaryBackId, 1.0f, "back"))

        // Avoid duplicate "2×" pill when the phone has a physical 2× telephoto (e.g., Xiaomi 14T Leica 2×)
        if (zoomMax >= 2.0f && !(physicalTeleId != null && physicalTeleMult == 2)) {
            lenses.add(LensInfo("z2", "2×", primaryBackId, 2.0f, "back"))
        }

        if (physicalTeleId != null) {
            lenses.add(LensInfo("tele", "${physicalTeleMult}×", physicalTeleId, physicalTeleMult.toFloat(), "back"))
        } else if (zoomMax >= 3.0f) {
            lenses.add(LensInfo("z3", "3×", primaryBackId, 3.0f, "back"))
        }

        if (frontId != null) {
            lenses.add(LensInfo("front", "Фронт", frontId, 1.0f, "front"))
        }

        DebugLog.log("CAM", "Final primaryBack=$primaryBackId uw=$physicalUwId($physicalUwFactor) tele=$physicalTeleId(${physicalTeleMult}x) lenses=${lenses.map { "${it.label}:${it.cameraId}" }}")
        return DiscoveryResult(
            primaryBackId = primaryBackId,
            physicalUwId = physicalUwId,
            physicalUwFactor = physicalUwFactor,
            physicalTeleId = physicalTeleId,
            physicalTeleFactor = physicalTeleMult.toFloat(),
            frontId = frontId,
            zoomMin = zoomMin,
            zoomMax = zoomMax,
            lenses = lenses
        )
    }

    private fun isFacing(camId: String, wanted: Int): Boolean {
        return runCatching {
            cameraManager.getCameraCharacteristics(camId).get(CameraCharacteristics.LENS_FACING) == wanted
        }.getOrDefault(false)
    }

    fun getZoomRangeFor(camId: String): Range<Float> {
        return runCatching {
            val chars = cameraManager.getCameraCharacteristics(camId)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                chars.get(CameraCharacteristics.CONTROL_ZOOM_RATIO_RANGE)?.let { return it }
            }
            val maxD = chars.get(CameraCharacteristics.SCALER_AVAILABLE_MAX_DIGITAL_ZOOM) ?: 4.0f
            Range(1.0f, maxD.coerceAtLeast(1.0f))
        }.getOrDefault(Range(1.0f, 4.0f))
    }

    private fun getPhysicalIdsCount(camId: String): Int {
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            runCatching { cameraManager.getCameraCharacteristics(camId).physicalCameraIds.size }.getOrDefault(0)
        } else 0
    }

    private fun getFocalFactor(camId: String): Float {
        return runCatching {
            val chars = cameraManager.getCameraCharacteristics(camId)
            val focal = chars.get(CameraCharacteristics.LENS_INFO_AVAILABLE_FOCAL_LENGTHS)?.firstOrNull() ?: return 0f
            val phys = chars.get(CameraCharacteristics.SENSOR_INFO_PHYSICAL_SIZE) ?: return 0f
            if (phys.width <= 0f) return 0f
            focal / phys.width
        }.getOrDefault(0f)
    }

    private fun ensureBgThread(): Handler {
        val existing = bgHandler
        if (existing != null && bgThread?.isAlive == true) return existing
        val t = HandlerThread("Zekam-Cam2").apply { start() }
        bgThread = t
        return Handler(t.looper).also { bgHandler = it }
    }

    private fun computeBitrate(w: Int, h: Int, fps: Int): Int {
        // Crisp CABAC High-Profile bitrates: sharp detail with zero 180KB Wi-Fi spikes!
        return when {
            w >= 1920 -> if (fps >= 50) 11_000_000 else 7_500_000
            w >= 1280 -> if (fps >= 50) 7_000_000 else 4_500_000
            else -> if (fps >= 50) 3_500_000 else 2_200_000
        }
    }

    /**
     * Starts or fast-swaps camera! If MediaCodec is already running at the exact same
     * (width, height, effectiveTargetFps), keeps MediaCodec + inputSurface alive and only
     * swaps CameraDevice/CameraCaptureSession (~200-300ms instead of ~1800ms!).
     */
    @SuppressLint("MissingPermission")
    fun start(
        cameraId: String,
        fallbackCameraId: String,
        width: Int,
        height: Int,
        requestedFps: Int,
        flash: Boolean,
        zoom: Float,
        exposure: Int
    ): Boolean {
        val handler = ensureBgThread()
        val ok = startOnSpecificCamera(cameraId, width, height, requestedFps, flash, zoom, exposure, handler)
        if (ok) return true

        if (cameraId != fallbackCameraId) {
            Log.w(TAG, "Opening cam=$cameraId failed, falling back to public cam=$fallbackCameraId")
            return startOnSpecificCamera(fallbackCameraId, width, height, requestedFps, flash, zoom, exposure, handler)
        }
        return false
    }

    @SuppressLint("MissingPermission")
    private fun startOnSpecificCamera(
        cameraId: String,
        width: Int,
        height: Int,
        requestedFps: Int,
        flash: Boolean,
        zoom: Float,
        exposure: Int,
        handler: Handler
    ): Boolean {
        val t0 = System.nanoTime()
        val chars = runCatching { cameraManager.getCameraCharacteristics(cameraId) }.getOrNull() ?: return false
        val zr = getZoomRangeFor(cameraId)
        val sensorZoomMin = zr.lower
        val sensorZoomMax = zr.upper.coerceAtMost(10.0f)
        val clampedZoom = zoom.coerceIn(sensorZoomMin, sensorZoomMax)

        val map = chars.get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP)
        val stdRanges = chars.get(CameraCharacteristics.CONTROL_AE_AVAILABLE_TARGET_FPS_RANGES)
            ?.toList().orEmpty()

        val isFrontLens = chars.get(CameraCharacteristics.LENS_FACING) == CameraMetadata.LENS_FACING_FRONT
        val allowHighSpeed = requestedFps >= 50 && clampedZoom >= 0.99f && !isFrontLens && !highSpeedBroken.get()

        var useHighSpeed = false
        var chosenRange: Range<Int> = Range(30, 30)
        var effectiveTargetFps = 30

        if (allowHighSpeed) {
            val std60 = stdRanges.firstOrNull { it.lower == 60 && it.upper == 60 }
                ?: stdRanges.filter { it.upper >= 60 }.maxByOrNull { it.lower }

            if (std60 != null) {
                useHighSpeed = false
                chosenRange = std60
                effectiveTargetFps = 60
            } else if (map != null) {
                val hsRanges = runCatching {
                    map.getHighSpeedVideoFpsRangesFor(Size(width, height))
                }.getOrNull()?.toList().orEmpty()
                DebugLog.log("CAM", "HighSpeed ranges for ${width}x${height}=$hsRanges")

                val hsPick = hsRanges
                    .filter { it.lower == it.upper && it.upper >= 60 }
                    .minByOrNull { it.upper }

                if (hsPick != null) {
                    useHighSpeed = true
                    chosenRange = hsPick
                    effectiveTargetFps = 60
                } else {
                    chosenRange = stdRanges.firstOrNull { it.lower == 30 && it.upper == 30 }
                        ?: stdRanges.maxByOrNull { it.upper } ?: Range(30, 30)
                    effectiveTargetFps = chosenRange.upper
                }
            }
        } else {
            chosenRange = stdRanges.firstOrNull { it.lower == 30 && it.upper == 30 }
                ?: stdRanges.filter { it.upper <= 30 }.maxByOrNull { it.lower }
                ?: Range(30, 30)
            effectiveTargetFps = chosenRange.upper
        }

        // Fast-swap check: reuse existing live MediaCodec + Surface if resolution & targetFps match!
        val canReuseCodec = mediaCodec != null &&
            inputSurface?.isValid == true &&
            codecWidth == width &&
            codecHeight == height &&
            codecFps == effectiveTargetFps

        if (canReuseCodec) {
            closeCameraOnly()
        } else {
            stop()
        }

        activeCameraId = cameraId
        activeWidth = width
        activeHeight = height
        activeRequestedFps = requestedFps
        activeZoomMin = sensorZoomMin
        activeZoomMax = sensorZoomMax
        flashEnabled = flash
        zoomRatio = clampedZoom
        exposureIndex = exposure
        isHighSpeed.set(useHighSpeed)
        activeFpsRange = chosenRange

        val surface = if (canReuseCodec && inputSurface?.isValid == true) {
            inputSurface!!
        } else {
            setupMediaCodec(width, height, effectiveTargetFps, handler)?.also {
                inputSurface = it
            } ?: return false
        }

        val openLatch = CountDownLatch(1)
        val closedLatch = CountDownLatch(1)
        var openedDevice: CameraDevice? = null
        var openError = false

        try {
            cameraManager.openCamera(cameraId, object : CameraDevice.StateCallback() {
                override fun onOpened(camera: CameraDevice) {
                    openedDevice = camera
                    openLatch.countDown()
                }
                override fun onDisconnected(camera: CameraDevice) {
                    camera.close()
                    openError = true
                    openLatch.countDown()
                }
                override fun onError(camera: CameraDevice, error: Int) {
                    Log.e(TAG, "CameraDevice[$cameraId] onError=$error")
                    camera.close()
                    openError = true
                    openLatch.countDown()
                }
                override fun onClosed(camera: CameraDevice) {
                    closedLatch.countDown()
                }
            }, handler)
        } catch (e: Exception) {
            Log.e(TAG, "openCamera($cameraId) threw: ${e.message}")
            if (!canReuseCodec) releaseCodecOnly()
            return false
        }

        if (!openLatch.await(2000, TimeUnit.MILLISECONDS) || openError || openedDevice == null) {
            DebugLog.log("CAM", "openCamera($cameraId) FAILED/TIMEOUT openError=$openError")
            openedDevice?.close()
            if (!canReuseCodec) releaseCodecOnly()
            return false
        }
        DebugLog.log("CAM", "openCamera($cameraId) OPENED OK | hs=$useHighSpeed range=$chosenRange tier=${codecFallbackTier.get()}")

        cameraDevice = openedDevice
        cameraClosedLatch = closedLatch
        encodedFramesTotal.set(0)
        cam2CapturedTotal.set(0)
        val mySeq = sessionSeq.incrementAndGet()
        running.set(true)

        val sessionOk = if (useHighSpeed) {
            createSessionInternal(openedDevice!!, surface, true, chosenRange, handler) || run {
                DebugLog.log("CAM", "HighSpeed session configure failed -> falling back to standard 30fps")
                isHighSpeed.set(false)
                val fbRange = stdRanges.firstOrNull { it.lower == 30 && it.upper == 30 } ?: Range(30, 30)
                activeFpsRange = fbRange
                effectiveTargetFps = fbRange.upper
                createSessionInternal(openedDevice!!, surface, false, fbRange, handler)
            }
        } else {
            createSessionInternal(openedDevice!!, surface, false, chosenRange, handler)
        }

        if (!sessionOk) {
            DebugLog.log("CAM", "createSessionInternal FAILED on cam=$cameraId")
            stop()
            return false
        }

        if (canReuseCodec) {
            // Immediately force an IDR keyframe so PC & local preview snap to the new sensor cleanly!
            requestSyncFrame()
        }

        // Universal MediaTek / HyperOS / vendor HAL watchdog:
        // If Camera2/MediaCodec configures without throwing but outputs 0 encoded frames in 1.6s,
        // automatically escalate: HighSpeed off -> Safe universal MediaFormat (tier 1) -> SW AVC encoder (tier 2)!
        handler.postDelayed({
            if (running.get() && sessionSeq.get() == mySeq && encodedFramesTotal.get() == 0) {
                val c2Frames = cam2CapturedTotal.get()
                DebugLog.log(
                    "WATCHDOG",
                    "0 encoded frames in 1600ms! cam=$cameraId cam2Captured=$c2Frames hs=${isHighSpeed.get()} tier=${codecFallbackTier.get()}"
                )
                if (isHighSpeed.get()) {
                    highSpeedBroken.set(true)
                    releaseCodecOnly()
                    startOnSpecificCamera(
                        cameraId, width, height, requestedFps,
                        flashEnabled, zoomRatio, exposureIndex, handler
                    )
                } else if (codecFallbackTier.get() < 2) {
                    val nextTier = codecFallbackTier.incrementAndGet()
                    DebugLog.log("WATCHDOG", "Escalating to codecFallbackTier=$nextTier (30 FPS safe restart)")
                    releaseCodecOnly()
                    startOnSpecificCamera(
                        cameraId, width, height, 30,
                        flashEnabled, zoomRatio, exposureIndex, handler
                    )
                }
            }
        }, 1600)

        onActualFpsChanged(effectiveTargetFps)
        val elapsedMs = (System.nanoTime() - t0) / 1_000_000L
        DebugLog.log(
            "CAM",
            "ACTIVE cam=$cameraId ${width}x${height}@${effectiveTargetFps} zoom=$zoomRatio hs=${isHighSpeed.get()} tier=${codecFallbackTier.get()} reused=$canReuseCodec in ${elapsedMs}ms"
        )
        return true
    }

    private fun ensureAnnexB(nal: ByteArray): ByteArray {
        if (nal.size >= 4 && nal[0] == 0.toByte() && nal[1] == 0.toByte() &&
            (nal[2] == 1.toByte() || (nal[2] == 0.toByte() && nal[3] == 1.toByte()))
        ) {
            return nal
        }
        val out = ByteArray(nal.size + 4)
        out[0] = 0; out[1] = 0; out[2] = 0; out[3] = 1
        System.arraycopy(nal, 0, out, 4, nal.size)
        return out
    }

    private fun setupMediaCodec(width: Int, height: Int, targetFps: Int, handler: Handler): Surface? {
        return try {
            val tier = codecFallbackTier.get()
            val codec = if (tier >= 2) {
                runCatching { MediaCodec.createByCodecName("c2.android.avc.encoder") }
                    .getOrElse { MediaCodec.createEncoderByType(MediaFormat.MIMETYPE_VIDEO_AVC) }
            } else {
                MediaCodec.createEncoderByType(MediaFormat.MIMETYPE_VIDEO_AVC)
            }
            DebugLog.log("CODEC", "Created encoder=${codec.name} tier=$tier ${width}x${height}@$targetFps")

            val fullFormat = MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AVC, width, height).apply {
                setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface)
                setInteger(MediaFormat.KEY_BIT_RATE, computeBitrate(width, height, targetFps))
                setInteger(MediaFormat.KEY_FRAME_RATE, targetFps)
                setInteger(MediaFormat.KEY_I_FRAME_INTERVAL, 1)
                if (tier == 0) {
                    // Use encoder's native High/Main Profile (CABAC = 2x sharper than Baseline!) with zero B-frames!
                    setInteger(MediaFormat.KEY_BITRATE_MODE, MediaCodecInfo.EncoderCapabilities.BITRATE_MODE_VBR)
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                        setFloat(MediaFormat.KEY_MAX_FPS_TO_ENCODER, targetFps.toFloat())
                    }
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                        setInteger(MediaFormat.KEY_LOW_LATENCY, 1)
                    }
                    setInteger(MediaFormat.KEY_LATENCY, 0)
                    setInteger(MediaFormat.KEY_MAX_B_FRAMES, 0)
                    setInteger(MediaFormat.KEY_PRIORITY, 0)
                }
            }

            encodedFramesWindow.set(0)
            fpsWindowStartNs = System.nanoTime()
            lastEncFrameNs = 0L
            maxEncGapMs = 0L
            lastCam2FrameNs = 0L
            maxCam2GapMs = 0L

            codec.setCallback(object : MediaCodec.Callback() {
                override fun onInputBufferAvailable(codec: MediaCodec, index: Int) {}

                override fun onOutputBufferAvailable(
                    codec: MediaCodec,
                    index: Int,
                    info: MediaCodec.BufferInfo
                ) {
                    if (!running.get()) {
                        runCatching { codec.releaseOutputBuffer(index, false) }
                        return
                    }
                    try {
                        val buf: ByteBuffer? = codec.getOutputBuffer(index)
                        if (buf != null && info.size > 0) {
                            buf.position(info.offset)
                            buf.limit(info.offset + info.size)
                            val bytes = ByteArray(info.size)
                            buf.get(bytes)

                            val isConfig = (info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG) != 0
                            val isKey = (info.flags and MediaCodec.BUFFER_FLAG_KEY_FRAME) != 0
                            if (isConfig) {
                                val cfg = ensureAnnexB(bytes)
                                latestConfigPacket = cfg
                                DebugLog.log("CODEC", "Config pkt (${cfg.size}B): ${DebugLog.hexPrefix(cfg, 12)}")
                            } else {
                                val total = encodedFramesTotal.incrementAndGet()
                                if (total == 1) {
                                    DebugLog.log("CODEC", "FIRST encoded frame! size=${bytes.size}B key=$isKey hdr=${DebugLog.hexPrefix(bytes, 10)}")
                                }
                                val c = encodedFramesWindow.incrementAndGet()
                                val now = System.nanoTime()
                                if (lastEncFrameNs != 0L) {
                                    val gapMs = (now - lastEncFrameNs) / 1_000_000L
                                    if (gapMs > maxEncGapMs) maxEncGapMs = gapMs
                                }
                                lastEncFrameNs = now
                                if (now - fpsWindowStartNs >= 2_000_000_000L) {
                                    val real = (c / ((now - fpsWindowStartNs) / 1e9)).toInt()
                                    val camGap = maxCam2GapMs
                                    val encGap = maxEncGapMs
                                    maxCam2GapMs = 0L
                                    maxEncGapMs = 0L
                                    DebugLog.log("FPS", "Real=$real FPS | maxCamGap=${camGap}ms maxEncGap=${encGap}ms | cam=$activeCameraId ${activeWidth}x${activeHeight} z=$zoomRatio tot=$total")
                                    encodedFramesWindow.set(0)
                                    fpsWindowStartNs = now
                                }
                            }
                            onPacket(if (isConfig) ensureAnnexB(bytes) else bytes, isConfig, isKey)
                        }
                    } catch (e: Exception) {
                        DebugLog.log("CODEC", "Output read error: ${e.message}")
                    } finally {
                        runCatching { codec.releaseOutputBuffer(index, false) }
                    }
                }

                override fun onError(codec: MediaCodec, e: MediaCodec.CodecException) {
                    DebugLog.log("CODEC", "onError: ${e.diagnosticInfo}")
                }

                override fun onOutputFormatChanged(codec: MediaCodec, format: MediaFormat) {
                    DebugLog.log("CODEC", "onOutputFormatChanged: $format")
                    val sps = format.getByteBuffer("csd-0")
                    val pps = format.getByteBuffer("csd-1")
                    if (sps != null && pps != null) {
                        val sb = ensureAnnexB(ByteArray(sps.remaining()).also { sps.duplicate().get(it) })
                        val pb = ensureAnnexB(ByteArray(pps.remaining()).also { pps.duplicate().get(it) })
                        val combined = ByteArray(sb.size + pb.size)
                        System.arraycopy(sb, 0, combined, 0, sb.size)
                        System.arraycopy(pb, 0, combined, sb.size, pb.size)
                        latestConfigPacket = combined
                        DebugLog.log("CODEC", "CSD extracted (${combined.size}B): ${DebugLog.hexPrefix(combined, 12)}")
                        onPacket(combined, true, false)
                    }
                }
            }, handler)

            try {
                codec.configure(fullFormat, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
            } catch (e: Exception) {
                DebugLog.log("CODEC", "Full MediaFormat rejected (${e.message}) -> retrying universal safe format")
                val safeFormat = MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AVC, width, height).apply {
                    setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface)
                    setInteger(MediaFormat.KEY_BIT_RATE, computeBitrate(width, height, targetFps))
                    setInteger(MediaFormat.KEY_FRAME_RATE, targetFps)
                    setInteger(MediaFormat.KEY_I_FRAME_INTERVAL, 1)
                }
                codec.configure(safeFormat, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
            }
            val surf = codec.createInputSurface()
            codec.start()
            mediaCodec = codec
            codecWidth = width
            codecHeight = height
            codecFps = targetFps
            DebugLog.log("CODEC", "Encoder started OK (surface valid=${surf.isValid})")
            surf
        } catch (e: Exception) {
            DebugLog.log("CODEC", "MediaCodec setup FAILED: ${e.javaClass.simpleName}: ${e.message}")
            null
        }
    }

    @Suppress("DEPRECATION")
    private fun createSessionInternal(
        device: CameraDevice,
        encoderSurf: Surface,
        highSpeed: Boolean,
        fpsRange: Range<Int>,
        handler: Handler
    ): Boolean {
        val latch = CountDownLatch(1)
        var ok = false
        val targets = listOf(encoderSurf)

        val callback = object : CameraCaptureSession.StateCallback() {
            override fun onConfigured(session: CameraCaptureSession) {
                captureSession = session
                try {
                    val builder = device.createCaptureRequest(CameraDevice.TEMPLATE_RECORD).apply {
                        addTarget(encoderSurf)
                        set(CaptureRequest.CONTROL_MODE, CameraMetadata.CONTROL_MODE_AUTO)
                        set(CaptureRequest.CONTROL_AE_MODE, CameraMetadata.CONTROL_AE_MODE_ON)
                        set(CaptureRequest.CONTROL_AE_TARGET_FPS_RANGE, fpsRange)
                        set(CaptureRequest.CONTROL_AF_MODE, CaptureRequest.CONTROL_AF_MODE_CONTINUOUS_VIDEO)
                        if (flashEnabled) {
                            set(CaptureRequest.FLASH_MODE, CameraMetadata.FLASH_MODE_TORCH)
                        }
                        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                            val safeZoom = if (highSpeed) zoomRatio.coerceAtLeast(1.0f) else zoomRatio
                            set(CaptureRequest.CONTROL_ZOOM_RATIO, safeZoom.coerceIn(activeZoomMin, activeZoomMax))
                        }
                        if (exposureIndex != 0) {
                            set(CaptureRequest.CONTROL_AE_EXPOSURE_COMPENSATION, exposureIndex)
                        }
                    }
                    previewBuilder = builder
                    applyRepeatingRequest(session, builder, highSpeed, handler)
                    ok = true
                } catch (e: Exception) {
                    Log.e(TAG, "Repeating request failed", e)
                    ok = false
                }
                latch.countDown()
            }

            override fun onConfigureFailed(session: CameraCaptureSession) {
                ok = false
                latch.countDown()
            }
        }

        try {
            if (highSpeed) {
                device.createConstrainedHighSpeedCaptureSession(targets, callback, handler)
            } else {
                device.createCaptureSession(targets, callback, handler)
            }
        } catch (e: Exception) {
            Log.e(TAG, "createCaptureSession threw", e)
            return false
        }

        latch.await(2000, TimeUnit.MILLISECONDS)
        return ok
    }

    private fun applyRepeatingRequest(
        session: CameraCaptureSession,
        builder: CaptureRequest.Builder,
        highSpeed: Boolean,
        handler: Handler
    ) {
        val captureCb = object : CameraCaptureSession.CaptureCallback() {
            override fun onCaptureCompleted(
                session: CameraCaptureSession,
                request: CaptureRequest,
                result: TotalCaptureResult
            ) {
                val n = cam2CapturedTotal.incrementAndGet()
                val nowNs = System.nanoTime()
                if (lastCam2FrameNs != 0L) {
                    val gapMs = (nowNs - lastCam2FrameNs) / 1_000_000L
                    if (gapMs > maxCam2GapMs) maxCam2GapMs = gapMs
                }
                lastCam2FrameNs = nowNs
                if (n == 1) {
                    DebugLog.log("CAM2", "FIRST Camera2 frame captured! (fpsRange=${result.get(CaptureResult.CONTROL_AE_TARGET_FPS_RANGE)})")
                }
            }

            override fun onCaptureFailed(
                session: CameraCaptureSession,
                request: CaptureRequest,
                failure: CaptureFailure
            ) {
                if (cam2CapturedTotal.get() < 5) {
                    DebugLog.log("CAM2", "onCaptureFailed reason=${failure.reason} frame=${failure.frameNumber}")
                }
            }
        }
        if (highSpeed && session is CameraConstrainedHighSpeedCaptureSession) {
            val burst = session.createHighSpeedRequestList(builder.build())
            session.setRepeatingBurst(burst, captureCb, handler)
        } else {
            session.setRepeatingRequest(builder.build(), captureCb, handler)
        }
    }

    fun setFlash(enable: Boolean) {
        flashEnabled = enable
        val h = bgHandler ?: return
        h.post {
            val s = captureSession ?: return@post
            val b = previewBuilder ?: return@post
            runCatching {
                b.set(
                    CaptureRequest.FLASH_MODE,
                    if (enable) CameraMetadata.FLASH_MODE_TORCH else CameraMetadata.FLASH_MODE_OFF
                )
                applyRepeatingRequest(s, b, isHighSpeed.get(), h)
            }
        }
    }

    fun setZoom(zoom: Float) {
        val clamped = zoom.coerceIn(activeZoomMin, activeZoomMax)
        zoomRatio = clamped
        val h = bgHandler ?: return
        h.post {
            val s = captureSession ?: return@post
            val b = previewBuilder ?: return@post
            runCatching {
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                    val safeZoom = if (isHighSpeed.get()) clamped.coerceAtLeast(1.0f) else clamped
                    b.set(CaptureRequest.CONTROL_ZOOM_RATIO, safeZoom)
                    applyRepeatingRequest(s, b, isHighSpeed.get(), h)
                }
            }
        }
    }

    fun setExposure(index: Int) {
        exposureIndex = index
        val h = bgHandler ?: return
        h.post {
            val s = captureSession ?: return@post
            val b = previewBuilder ?: return@post
            runCatching {
                b.set(CaptureRequest.CONTROL_AE_EXPOSURE_COMPENSATION, index)
                applyRepeatingRequest(s, b, isHighSpeed.get(), h)
            }
        }
    }

    fun requestSyncFrame() {
        val h = bgHandler ?: return
        h.post {
            runCatching {
                val b = Bundle().apply { putInt(MediaCodec.PARAMETER_KEY_REQUEST_SYNC_FRAME, 0) }
                mediaCodec?.setParameters(b)
            }
        }
    }

    private fun closeCameraOnly() {
        val dev = cameraDevice
        val sess = captureSession
        val latch = cameraClosedLatch
        cameraDevice = null
        captureSession = null
        previewBuilder = null
        cameraClosedLatch = null

        runCatching { sess?.stopRepeating() }
        runCatching { sess?.abortCaptures() }
        runCatching { sess?.close() }
        if (dev != null) {
            runCatching { dev.close() }
            runCatching { latch?.await(450, TimeUnit.MILLISECONDS) }
        }
    }

    private fun releaseCodecOnly() {
        runCatching { mediaCodec?.stop() }
        runCatching { mediaCodec?.release() }
        mediaCodec = null
        runCatching { inputSurface?.release() }
        inputSurface = null
        codecWidth = 0
        codecHeight = 0
        codecFps = 0
    }

    fun stop() {
        running.set(false)
        closeCameraOnly()
        releaseCodecOnly()
    }

    fun releaseThread() {
        stop()
        bgThread?.quitSafely()
        bgThread = null
        bgHandler = null
    }
}

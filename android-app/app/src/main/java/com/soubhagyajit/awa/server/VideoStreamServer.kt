package com.soubhagyajit.awa.server

import android.os.Build
import android.util.Log
import com.soubhagyajit.awa.DebugLog
import com.soubhagyajit.awa.camera.LensInfo
import com.soubhagyajit.awa.viewModel.CameraViewModel
import io.ktor.http.*
import io.ktor.serialization.kotlinx.json.json
import io.ktor.server.application.*
import io.ktor.server.cio.*
import io.ktor.server.engine.*
import io.ktor.server.plugins.contentnegotiation.ContentNegotiation
import io.ktor.server.plugins.cors.routing.CORS
import io.ktor.server.response.*
import io.ktor.server.routing.*
import kotlinx.coroutines.*
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import java.io.OutputStream
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.InetAddress
import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.TimeUnit

object VideoStreamServer {

    const val DISCOVERY_UDP_PORT = 45678

    @Serializable
    data class FeaturesResponse(
        val resolutions: List<String>,
        val exposure_lower: Int,
        val exposure_upper: Int,
        val has_zoom: Boolean,
        val zoom_min: Float,
        val zoom_max: Float,
        val lenses: List<LensInfo>,
        val server_port: Int = 8080
    )

    @Serializable
    data class SettingsResponse(
        val camera: String,
        val active_lens_id: String,
        val resolution_str: String,
        val zoom: Float,
        val zoom_min: Float,
        val zoom_max: Float,
        val exposure_index: Int,
        val flash: Boolean = false,
        val has_flash_unit: Boolean = true,
        val fps: Int
    )

    @Serializable
    data class SettingsUpdateRequest(
        val exposure_index: Int? = null,
        val zoom: Float? = null,
        val flash: Boolean? = null,
        val resolution_str: String? = null,
        val lens_id: String? = null,
        val switchCamera: Boolean? = null,
        val camera: String? = null,
        val fps: Int? = null
    )

    data class H264Packet(
        val data: ByteArray,
        val isConfig: Boolean,
        val isKeyFrame: Boolean
    )

    var featuresProvider: (() -> FeaturesResponse)? = null
    var settingsProvider: (() -> SettingsResponse)? = null
    var onSettingsUpdated: (suspend (SettingsUpdateRequest) -> Result<Unit>)? = null
    var onH264ClientConnected: (() -> ByteArray?)? = null
    var onUserConnected: (() -> Unit)? = null
    var onUserDisconnected: (() -> Unit)? = null

    private var server: EmbeddedServer<*, *>? = null
    private var beaconScope: CoroutineScope? = null

    // Local preview SharedFlow (used by on-phone preview decoder)
    private val _h264Flow = MutableSharedFlow<H264Packet>(
        replay = 0,
        extraBufferCapacity = 16,
        onBufferOverflow = BufferOverflow.DROP_OLDEST
    )
    val h264Flow: SharedFlow<H264Packet> = _h264Flow.asSharedFlow()

    // Per-HTTP-client dedicated 40-frame (~660ms) H.264-aware queue:
    // Absorbs Wi-Fi micro-stalls with ZERO dropped P-frames (eliminates 1-second freezes!).
    // If a client stalls >660ms, drops cleanly to next IDR & requests instant sync frame!
    private class ClientQueue {
        val queue = ArrayBlockingQueue<H264Packet>(40)
        @Volatile var waitingForIdr = false
    }
    private val httpClients = CopyOnWriteArrayList<ClientQueue>()

    fun publishH264(data: ByteArray, isConfig: Boolean, isKeyFrame: Boolean) {
        val pkt = H264Packet(data, isConfig, isKeyFrame)
        _h264Flow.tryEmit(pkt)

        for (client in httpClients) {
            if (isConfig) {
                if (!client.queue.offer(pkt)) {
                    client.queue.poll()
                    client.queue.offer(pkt)
                }
                continue
            }
            if (client.waitingForIdr) {
                if (isKeyFrame || containsIdrOrSps(data)) {
                    client.waitingForIdr = false
                    client.queue.offer(pkt)
                }
                continue
            }
            if (!client.queue.offer(pkt)) {
                // Queue hit 40 frames (~660ms Wi-Fi stall): cleanly flush stale P-frames & request immediate IDR!
                client.queue.clear()
                if (isKeyFrame || containsIdrOrSps(data)) {
                    client.queue.offer(pkt)
                } else {
                    client.waitingForIdr = true
                    DebugLog.log("HTTP", "Wi-Fi buffer overflow (40f) — requesting instant IDR")
                    onH264ClientConnected?.invoke()
                }
            }
        }
    }

    fun start(port: Int = 8080) {
        if (server != null) return

        server = embeddedServer(CIO, port = port) {
            install(ContentNegotiation) {
                json(
                    Json {
                        prettyPrint = false
                        ignoreUnknownKeys = true
                        encodeDefaults = true
                    }
                )
            }
            install(CORS) {
                anyHost()
                allowMethod(HttpMethod.Get)
                allowMethod(HttpMethod.Post)
                allowHeader(HttpHeaders.ContentType)
            }
            routing {
                get("/h264") {
                    onUserConnected?.invoke()
                    try {
                        call.respondOutputStream(
                            contentType = ContentType.Application.OctetStream,
                            status = HttpStatusCode.OK
                        ) {
                            streamH264(this)
                        }
                    } finally {
                        onUserDisconnected?.invoke()
                    }
                }

                get("/debug") {
                    call.respondText(
                        text = DebugLog.exportFullText(),
                        contentType = ContentType.Text.Plain.withCharset(Charsets.UTF_8)
                    )
                }

                get("/features") {
                    val response = featuresProvider?.invoke() ?: FeaturesResponse(
                        resolutions = listOf("1280x720", "1920x1080"),
                        exposure_lower = -4,
                        exposure_upper = 4,
                        has_zoom = true,
                        zoom_min = 0.6f,
                        zoom_max = 10.0f,
                        lenses = emptyList()
                    )
                    call.respond(response)
                }

                get("/settings") {
                    val response = settingsProvider?.invoke() ?: defaultSettings()
                    call.respond(response)
                }

                get("/control") {
                    val params = call.request.queryParameters
                    val isFast = params["fast"] == "1"
                    if (!isFast) Log.d("ZEKAM", "Control: $params")
                    val update = SettingsUpdateRequest(
                        camera = params["camera"],
                        lens_id = params["lens_id"],
                        resolution_str = params["resolution_str"],
                        zoom = params["zoom"]?.toFloatOrNull(),
                        flash = params["flash"]?.toBooleanStrictOrNull(),
                        exposure_index = params["exposure_index"]?.toIntOrNull(),
                        switchCamera = if (params.contains("switch_camera")) true else null,
                        fps = params["fps"]?.toIntOrNull()
                    )

                    val result = onSettingsUpdated?.invoke(update) ?: Result.success(Unit)
                    result.fold(
                        onSuccess = {
                            if (isFast) {
                                call.respond(HttpStatusCode.NoContent)
                            } else {
                                call.respond(HttpStatusCode.OK, settingsProvider?.invoke() ?: defaultSettings())
                            }
                        },
                        onFailure = { err ->
                            call.respond(HttpStatusCode.BadRequest, mapOf("error" to (err.message ?: "Error")))
                        }
                    )
                }
            }
        }.start(wait = false)

        startDiscoveryBeacon(port)
    }

    /** Broadcasts UDP discovery beacon directly out of every Wi-Fi subnet interface (bypasses VPN tun0!). */
    private fun startDiscoveryBeacon(httpPort: Int) {
        beaconScope?.cancel()
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
        beaconScope = scope
        scope.launch {
            val deviceName = "${Build.MANUFACTURER} ${Build.MODEL}".trim().replace("\"", "")
            while (isActive) {
                runCatching {
                    val nifs = java.net.NetworkInterface.getNetworkInterfaces()
                    if (nifs != null) {
                        for (nif in nifs) {
                            if (!nif.isUp || nif.isLoopback) continue
                            if (!nif.name.startsWith("wlan") && !nif.name.startsWith("ap") && !nif.name.startsWith("eth")) continue
                            for (ifAddr in nif.interfaceAddresses) {
                                val local = ifAddr.address as? java.net.Inet4Address ?: continue
                                val bcast = ifAddr.broadcast ?: InetAddress.getByName("255.255.255.255")
                                val ip = local.hostAddress ?: continue
                                val payload = """{"app":"zekam","name":"$deviceName","ip":"$ip","port":$httpPort}"""
                                val bytes = payload.toByteArray(Charsets.UTF_8)
                                runCatching {
                                    DatagramSocket(0, local).use { sock ->
                                        sock.broadcast = true
                                        sock.send(DatagramPacket(bytes, bytes.size, bcast, DISCOVERY_UDP_PORT))
                                    }
                                }
                            }
                        }
                    }
                }
                delay(1000)
            }
        }
    }

    private fun writeLengthPrefixedSingleSyscall(out: OutputStream, data: ByteArray) {
        val len = data.size
        // Pack 4-byte length header + H.264 NAL payload into ONE contiguous buffer (1 TCP write, zero split packets!)
        val framed = ByteArray(4 + len)
        framed[0] = ((len ushr 24) and 0xFF).toByte()
        framed[1] = ((len ushr 16) and 0xFF).toByte()
        framed[2] = ((len ushr 8) and 0xFF).toByte()
        framed[3] = (len and 0xFF).toByte()
        System.arraycopy(data, 0, framed, 4, len)
        out.write(framed)
        out.flush()
    }

    private fun containsIdrOrSps(data: ByteArray): Boolean {
        var i = 0
        while (i + 4 < data.size) {
            if (data[i] == 0.toByte() && data[i + 1] == 0.toByte()) {
                val nalOff = when {
                    data[i + 2] == 1.toByte() -> i + 3
                    data[i + 2] == 0.toByte() && data[i + 3] == 1.toByte() -> i + 4
                    else -> -1
                }
                if (nalOff in 0 until data.size) {
                    val nalType = data[nalOff].toInt() and 0x1F
                    if (nalType == 5 || nalType == 7) return true
                    i = nalOff + 1
                    continue
                }
            }
            i++
        }
        return false
    }

    private suspend fun streamH264(outputStream: OutputStream) = withContext(Dispatchers.IO) {
        DebugLog.log("HTTP", "Client connected to /h264")
        val client = ClientQueue()
        httpClients.add(client)

        var sentPackets = 0L
        try {
            val cachedCfg = onH264ClientConnected?.invoke()
            if (cachedCfg != null && cachedCfg.isNotEmpty()) {
                DebugLog.log("HTTP", "Sending cached SPS/PPS (${cachedCfg.size}B): ${DebugLog.hexPrefix(cachedCfg, 10)}")
                writeLengthPrefixedSingleSyscall(outputStream, cachedCfg)
            } else {
                DebugLog.log("HTTP", "No cached SPS/PPS yet — waiting for encoder")
            }

            var gotFirst = false
            var maxWriteMs = 0L
            var peakQ = 0
            var netWinStart = System.nanoTime()
            while (currentCoroutineContext().isActive) {
                val qSize = client.queue.size
                if (qSize > peakQ) peakQ = qSize
                val pkt = client.queue.poll(200, TimeUnit.MILLISECONDS) ?: continue
                if (!gotFirst && (pkt.isConfig || pkt.isKeyFrame || containsIdrOrSps(pkt.data))) {
                    gotFirst = true
                    DebugLog.log("HTTP", "First key/cfg pkt sent (${pkt.data.size}B, cfg=${pkt.isConfig}, key=${pkt.isKeyFrame}): ${DebugLog.hexPrefix(pkt.data, 10)}")
                }
                if (gotFirst) {
                    val wt0 = System.nanoTime()
                    writeLengthPrefixedSingleSyscall(outputStream, pkt.data)
                    val wMs = (System.nanoTime() - wt0) / 1_000_000L
                    if (wMs > maxWriteMs) maxWriteMs = wMs
                    sentPackets++
                    if (sentPackets == 60L) {
                        DebugLog.log("HTTP", "Stream healthy: 60 packets delivered to PC")
                    }
                    val nowNs = System.nanoTime()
                    if (nowNs - netWinStart >= 4_000_000_000L) {
                        if (maxWriteMs >= 40L || peakQ >= 5) {
                            DebugLog.log("NET", "4s stats: maxTcpWrite=${maxWriteMs}ms peakQ=$peakQ sent=$sentPackets")
                        }
                        maxWriteMs = 0L
                        peakQ = 0
                        netWinStart = nowNs
                    }
                }
            }
        } catch (e: Exception) {
            DebugLog.log("HTTP", "Client /h264 ended after $sentPackets pkts: ${e.message}")
        } finally {
            httpClients.remove(client)
        }
    }

    private fun defaultSettings() = SettingsResponse(
        camera = "back",
        active_lens_id = "main",
        resolution_str = "1920x1080",
        zoom = 1.0f,
        zoom_min = 0.6f,
        zoom_max = 10.0f,
        exposure_index = 0,
        flash = false,
        has_flash_unit = true,
        fps = 60
    )

    fun stop() {
        beaconScope?.cancel()
        beaconScope = null
        runCatching { server?.stop(300, 800) }
        server = null
    }
}

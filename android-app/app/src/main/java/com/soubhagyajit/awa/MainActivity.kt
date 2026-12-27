package com.soubhagyajit.awa

import android.Manifest
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.SurfaceTexture
import android.os.Build
import android.os.Bundle
import android.view.Surface
import android.view.TextureView
import android.view.WindowManager
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.animateColorAsState
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import com.soubhagyajit.awa.camera.LensInfo
import com.soubhagyajit.awa.camera.LocalH264PreviewDecoder
import com.soubhagyajit.awa.ui.theme.AWATheme
import com.soubhagyajit.awa.viewModel.CameraViewModel
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        setContent {
            AWATheme(darkTheme = true, dynamicColor = true) {
                Surface(
                    modifier = Modifier.fillMaxSize(),
                    color = MaterialTheme.colorScheme.background
                ) {
                    ZekamScreen(
                        onDimScreen = { dim ->
                            val lp = window.attributes
                            lp.screenBrightness =
                                if (dim) 0.01f else WindowManager.LayoutParams.BRIGHTNESS_OVERRIDE_NONE
                            window.attributes = lp
                        }
                    )
                }
            }
        }
    }
}

/**
 * Original Material You Expressive "Aperture-Eye" logo for Zekam (no letter Z).
 */
@Composable
private fun ZekamLogoMark(modifier: Modifier = Modifier) {
    Canvas(modifier = modifier) {
        val w = size.minDimension
        val cx = size.width / 2f
        val cy = size.height / 2f

        // Pure Green Material You squircle base
        drawRoundRect(
            color = Color(0xFF171E14),
            topLeft = Offset((size.width - w) / 2f, (size.height - w) / 2f),
            size = Size(w, w),
            cornerRadius = CornerRadius(w * 0.28f, w * 0.28f)
        )
        drawCircle(
            color = Color(0xFF222D1E),
            radius = w * 0.36f,
            center = Offset(cx, cy)
        )
        drawCircle(
            color = Color(0xFF131911),
            radius = w * 0.31f,
            center = Offset(cx, cy)
        )

        val arcR = w * 0.245f
        val arcTopLeft = Offset(cx - arcR, cy - arcR)
        val arcSize = Size(arcR * 2f, arcR * 2f)
        val stroke = Stroke(width = w * 0.072f, cap = StrokeCap.Round)

        drawArc(
            color = Color(0xFFD8FAC2),
            startAngle = 152f,
            sweepAngle = 158f,
            useCenter = false,
            topLeft = arcTopLeft,
            size = arcSize,
            style = stroke
        )
        drawArc(
            color = Color(0xFF7AD459),
            startAngle = 332f,
            sweepAngle = 158f,
            useCenter = false,
            topLeft = arcTopLeft,
            size = arcSize,
            style = stroke
        )

        drawCircle(
            color = Color(0xFF10150E),
            radius = w * 0.135f,
            center = Offset(cx, cy)
        )
        drawCircle(
            color = Color(0xFFB7F397),
            radius = w * 0.092f,
            center = Offset(cx, cy)
        )
        drawCircle(
            color = Color.White,
            radius = w * 0.027f,
            center = Offset(cx - w * 0.036f, cy - w * 0.034f)
        )
    }
}

@Composable
fun ZekamScreen(onDimScreen: (Boolean) -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val state by CameraViewModel.sharedState.collectAsState()

    var lang by remember { mutableStateOf(ZekamI18n.loadLang(context)) }
    val str = remember(lang) { ZekamI18n.strings(lang) }
    val onToggleLang: () -> Unit = {
        val next = if (lang == "ru") "en" else "ru"
        lang = next
        ZekamI18n.saveLang(context, next)
    }
    var hasPermission by remember { mutableStateOf(false) }
    var showPreview by remember { mutableStateOf(false) }
    var showHelp by remember { mutableStateOf(false) }
    var showDebug by remember { mutableStateOf(false) }
    var oledBlackout by remember { mutableStateOf(false) }
    var deviceIps by remember { mutableStateOf(CameraViewModel.getDeviceIps()) }
    var availableUpdate by remember { mutableStateOf<AppUpdater.AvailableUpdate?>(null) }
    var showUpdateDialog by remember { mutableStateOf(false) }
    var updateProgress by remember { mutableStateOf<Int?>(null) }
    val debugLines by DebugLog.lines.collectAsState()

    val requiredPerms = remember {
        buildList {
            add(Manifest.permission.CAMERA)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                add(Manifest.permission.POST_NOTIFICATIONS)
            }
        }.toTypedArray()
    }

    val permissionLauncher = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.RequestMultiplePermissions()
    ) {
        hasPermission = ContextCompat.checkSelfPermission(
            context,
            Manifest.permission.CAMERA
        ) == PackageManager.PERMISSION_GRANTED
        if (hasPermission) CameraViewModel.previewDiscovery(context)
    }

    LaunchedEffect(Unit) {
        hasPermission = ContextCompat.checkSelfPermission(
            context,
            Manifest.permission.CAMERA
        ) == PackageManager.PERMISSION_GRANTED
        if (!hasPermission) {
            permissionLauncher.launch(requiredPerms)
        } else {
            CameraViewModel.previewDiscovery(context)
        }
        while (true) {
            deviceIps = CameraViewModel.getDeviceIps()
            delay(4000)
        }
    }

    LaunchedEffect(Unit) {
        delay(1000)
        val upd = AppUpdater.checkForUpdate()
        if (upd != null) {
            availableUpdate = upd
            showUpdateDialog = true
        }
    }

    LaunchedEffect(oledBlackout) { onDimScreen(oledBlackout) }

    if (oledBlackout) {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .background(Color.Black)
                .pointerInput(Unit) {
                    detectTapGestures(onDoubleTap = { oledBlackout = false })
                },
            contentAlignment = Alignment.Center
        ) {
            Text(
                text = str.doubleTapWake,
                color = Color(0xFF33363C),
                style = MaterialTheme.typography.labelMedium
            )
        }
        return
    }

    val cs = MaterialTheme.colorScheme

    if (!hasPermission) {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .systemBarsPadding()
                .padding(20.dp),
            contentAlignment = Alignment.Center
        ) {
            Surface(
                shape = RoundedCornerShape(28.dp),
                color = cs.surfaceContainerHigh,
                modifier = Modifier.widthIn(max = 360.dp)
            ) {
                Column(
                    modifier = Modifier.padding(24.dp),
                    horizontalAlignment = Alignment.CenterHorizontally
                ) {
                    ZekamLogoMark(modifier = Modifier.size(56.dp))
                    Spacer(Modifier.height(12.dp))
                    Text("Zekam", style = MaterialTheme.typography.titleLarge)
                    Spacer(Modifier.height(6.dp))
                    Text(
                        str.cameraPermDesc,
                        style = MaterialTheme.typography.bodySmall,
                        color = cs.onSurfaceVariant
                    )
                    Spacer(Modifier.height(18.dp))
                    Button(
                        onClick = { permissionLauncher.launch(requiredPerms) },
                        shape = CircleShape,
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(44.dp)
                    ) {
                        Text(str.allowBtn, style = MaterialTheme.typography.labelLarge)
                    }
                }
            }
        }
        return
    }

    val serviceIntent = remember { Intent(context, WebcamService::class.java) }
    val onToggleStream: () -> Unit = {
        if (!state.isStreaming) {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                context.startForegroundService(serviceIntent)
            } else {
                context.startService(serviceIntent)
            }
        } else {
            showPreview = false
            context.stopService(serviceIntent)
        }
    }

    val backLenses = remember(state.lenses) { state.lenses.filter { it.facing == "back" } }
    val primaryIp = deviceIps.firstOrNull()

    BoxWithConstraints(
        modifier = Modifier
            .fillMaxSize()
            .systemBarsPadding()
            .padding(horizontal = 12.dp, vertical = 10.dp)
    ) {
        val isLandscape = maxWidth > maxHeight

        if (isLandscape) {
            // ==================== LANDSCAPE PC-STYLE 2-PANE LAYOUT ====================
            Row(
                modifier = Modifier.fillMaxSize(),
                horizontalArrangement = Arrangement.spacedBy(10.dp)
            ) {
                // LEFT PANE (~58%): Viewfinder / Status Canvas + Floating Lens Bar (exact PC Zekam vibe!)
                ViewfinderPane(
                    state = state,
                    showPreview = showPreview,
                    primaryIp = primaryIp,
                    backLenses = backLenses,
                    onSelectLens = { lens -> scope.launch { CameraViewModel.selectLensEverywhere(lens) } },
                    modifier = Modifier
                        .weight(1.42f)
                        .fillMaxHeight()
                )

                // RIGHT PANE (~42%): Compact Zero-Scroll Control Deck
                Column(
                    modifier = Modifier
                        .weight(1f)
                        .fillMaxHeight(),
                    verticalArrangement = Arrangement.spacedBy(8.dp)
                ) {
                    // Compact Brand Bar + Start/Stop Pill
                    Surface(
                        shape = RoundedCornerShape(22.dp),
                        color = cs.surfaceContainerHigh,
                        modifier = Modifier.fillMaxWidth()
                    ) {
                        Column(
                            modifier = Modifier.padding(10.dp),
                            verticalArrangement = Arrangement.spacedBy(8.dp)
                        ) {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.SpaceBetween,
                                verticalAlignment = Alignment.CenterVertically
                            ) {
                                Row(
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(8.dp)
                                ) {
                                    ZekamLogoMark(modifier = Modifier.size(30.dp))
                                    Text(
                                        text = "Zekam",
                                        style = MaterialTheme.typography.titleMedium,
                                        color = cs.onSurface
                                    )
                                }
                                Row(
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(6.dp)
                                ) {
                                    availableUpdate?.let {
                                        UpdateChipButton(
                                            progress = updateProgress,
                                            label = str.updateChip,
                                            onClick = { showUpdateDialog = true }
                                        )
                                    }
                                    StatusPill(isStreaming = state.isStreaming, str = str)
                                    if (BuildConfig.ZEKAM_DEBUG) {
                                        DebugChipButton(label = str.debugChip, onClick = { showDebug = true })
                                    }
                                    LangChipButton(code = str.langCode, onClick = onToggleLang)
                                    HelpIconButton(onClick = { showHelp = true })
                                }
                            }

                            StreamPowerButton(
                                isStreaming = state.isStreaming,
                                str = str,
                                onClick = onToggleStream,
                                height = 40.dp
                            )
                        }
                    }

                    // Compact Quality + Smooth Zoom Card
                    Surface(
                        shape = RoundedCornerShape(22.dp),
                        color = cs.surfaceContainer,
                        modifier = Modifier
                            .fillMaxWidth()
                            .weight(1f)
                    ) {
                        Column(
                            modifier = Modifier
                                .fillMaxSize()
                                .padding(horizontal = 12.dp, vertical = 10.dp),
                            verticalArrangement = Arrangement.SpaceBetween
                        ) {
                            QualityFpsRow(
                                state = state,
                                onSelectRes = { r -> scope.launch { CameraViewModel.updateConfigEverywhere(res = r) } },
                                onSelectFps = { f -> scope.launch { CameraViewModel.updateConfigEverywhere(fps = f) } },
                                chipHeight = 32.dp
                            )

                            CompactZoomBar(
                                state = state,
                                label = str.zoomLabel,
                                onZoomChange = { z -> scope.launch { CameraViewModel.updateConfigEverywhere(zoom = z) } }
                            )
                        }
                    }

                    // Compact 4-Icon Pixel Dock Row
                    ActionDockRow(
                        state = state,
                        showPreview = showPreview,
                        str = str,
                        onSwitchFacing = { scope.launch { CameraViewModel.updateConfigEverywhere(toggleFacing = true) } },
                        onToggleTorch = { scope.launch { CameraViewModel.updateConfigEverywhere(toggleTorch = true) } },
                        onTogglePreview = { showPreview = !showPreview },
                        onBlackout = {
                            showPreview = false
                            oledBlackout = true
                        },
                        tileHeight = 52.dp
                    )
                }
            }
        } else {
            // ==================== COMPACT PORTRAIT SINGLE-SCREEN LAYOUT ====================
            Column(
                modifier = Modifier.fillMaxSize(),
                verticalArrangement = Arrangement.spacedBy(10.dp)
            ) {
                // 1. Slim Brand Header
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 4.dp),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(9.dp)
                    ) {
                        ZekamLogoMark(modifier = Modifier.size(34.dp))
                        Text(
                            text = "Zekam",
                            style = MaterialTheme.typography.titleLarge,
                            color = cs.onBackground
                        )
                    }
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp)
                    ) {
                        availableUpdate?.let {
                            UpdateChipButton(
                                progress = updateProgress,
                                label = str.updateChip,
                                onClick = { showUpdateDialog = true }
                            )
                        }
                        StatusPill(isStreaming = state.isStreaming, str = str)
                        if (BuildConfig.ZEKAM_DEBUG) {
                            DebugChipButton(label = str.debugChip, onClick = { showDebug = true })
                        }
                        LangChipButton(code = str.langCode, onClick = onToggleLang)
                        HelpIconButton(onClick = { showHelp = true })
                    }
                }

                // 2. Viewfinder / Status Card with Floating Lens Bar
                ViewfinderPane(
                    state = state,
                    showPreview = showPreview,
                    primaryIp = primaryIp,
                    backLenses = backLenses,
                    onSelectLens = { lens -> scope.launch { CameraViewModel.selectLensEverywhere(lens) } },
                    modifier = Modifier
                        .fillMaxWidth()
                        .weight(1f)
                )

                // 3. Compact Power Pill
                StreamPowerButton(
                    isStreaming = state.isStreaming,
                    str = str,
                    onClick = onToggleStream,
                    height = 46.dp
                )

                // 4. Compact Quality & Smooth Zoom Card
                Surface(
                    shape = RoundedCornerShape(22.dp),
                    color = cs.surfaceContainer,
                    modifier = Modifier.fillMaxWidth()
                ) {
                    Column(
                        modifier = Modifier.padding(horizontal = 14.dp, vertical = 12.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp)
                    ) {
                        QualityFpsRow(
                            state = state,
                            onSelectRes = { r -> scope.launch { CameraViewModel.updateConfigEverywhere(res = r) } },
                            onSelectFps = { f -> scope.launch { CameraViewModel.updateConfigEverywhere(fps = f) } },
                            chipHeight = 34.dp
                        )
                        CompactZoomBar(
                            state = state,
                            label = str.zoomLabel,
                            onZoomChange = { z -> scope.launch { CameraViewModel.updateConfigEverywhere(zoom = z) } }
                        )
                    }
                }

                // 5. Compact 4-Tile Action Dock
                ActionDockRow(
                    state = state,
                    showPreview = showPreview,
                    str = str,
                    onSwitchFacing = { scope.launch { CameraViewModel.updateConfigEverywhere(toggleFacing = true) } },
                    onToggleTorch = { scope.launch { CameraViewModel.updateConfigEverywhere(toggleTorch = true) } },
                    onTogglePreview = { showPreview = !showPreview },
                    onBlackout = {
                        showPreview = false
                        oledBlackout = true
                    },
                    tileHeight = 56.dp
                )
            }
        }
    }

    if (showUpdateDialog && availableUpdate != null) {
        val upd = availableUpdate!!
        AlertDialog(
            onDismissRequest = { if (updateProgress == null) showUpdateDialog = false },
            shape = RoundedCornerShape(28.dp),
            containerColor = Color(0xFF161D14),
            title = {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(12.dp)
                ) {
                    ZekamLogoMark(modifier = Modifier.size(38.dp))
                    Column {
                        Text(
                            text = str.updateBadge,
                            style = MaterialTheme.typography.labelSmall,
                            color = Color(0xFFB7F397),
                            fontSize = 10.sp
                        )
                        Text(
                            text = str.updateTitle,
                            style = MaterialTheme.typography.titleMedium,
                            color = Color(0xFFECF2E8)
                        )
                    }
                }
            },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    if (upd.notes.isNotBlank()) {
                        Surface(
                            shape = RoundedCornerShape(18.dp),
                            color = Color(0xFF10150E),
                            modifier = Modifier.fillMaxWidth()
                        ) {
                            Column(
                                modifier = Modifier.padding(14.dp),
                                verticalArrangement = Arrangement.spacedBy(4.dp)
                            ) {
                                Text(
                                    text = str.whatsNew,
                                    style = MaterialTheme.typography.labelMedium,
                                    color = Color(0xFFB7F397)
                                )
                                Text(
                                    text = upd.notes,
                                    style = MaterialTheme.typography.bodySmall,
                                    color = Color(0xFFD6E0D1)
                                )
                            }
                        }
                    }
                    if (updateProgress != null) {
                        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.SpaceBetween
                            ) {
                                Text(
                                    text = str.downloadingApk,
                                    style = MaterialTheme.typography.labelSmall,
                                    color = Color(0xFFCFD8CA)
                                )
                                Text(
                                    text = "${updateProgress}%",
                                    style = MaterialTheme.typography.labelSmall,
                                    color = Color(0xFFB7F397)
                                )
                            }
                            LinearProgressIndicator(
                                progress = { (updateProgress ?: 0) / 100f },
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .height(8.dp)
                                    .clip(CircleShape),
                                color = Color(0xFFB7F397),
                                trackColor = Color(0xFF243020)
                            )
                        }
                    }
                }
            },
            confirmButton = {
                Button(
                    enabled = updateProgress == null,
                    onClick = {
                        if (updateProgress != null) return@Button
                        updateProgress = 1
                        scope.launch {
                            val res = AppUpdater.downloadAndInstall(context, upd.downloadUrl) { pct ->
                                updateProgress = pct
                            }
                            updateProgress = null
                            res.onFailure {
                                Toast.makeText(context, "${str.updateErrorPrefix}${it.message}", Toast.LENGTH_SHORT).show()
                            }
                        }
                    },
                    shape = CircleShape,
                    colors = ButtonDefaults.buttonColors(
                        containerColor = Color(0xFFB7F397),
                        contentColor = Color(0xFF0E2D04)
                    )
                ) {
                    Text(if (updateProgress != null) "${updateProgress}%" else str.updateNow)
                }
            },
            dismissButton = {
                if (updateProgress == null) {
                    TextButton(onClick = { showUpdateDialog = false }) {
                        Text(str.later, color = Color(0xFF93A08D))
                    }
                }
            }
        )
    }

    if (showDebug && BuildConfig.ZEKAM_DEBUG) {
        val scroll = rememberScrollState()
        LaunchedEffect(debugLines.size) {
            scroll.animateScrollTo(scroll.maxValue)
        }
        AlertDialog(
            onDismissRequest = { showDebug = false },
            shape = RoundedCornerShape(24.dp),
            containerColor = Color(0xFF141A12),
            title = {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Text(str.debugTitle, style = MaterialTheme.typography.titleMedium, color = Color(0xFFB7F397))
                    Text(
                        text = str.debugLinesCount(debugLines.size),
                        style = MaterialTheme.typography.labelSmall,
                        color = Color(0xFF93A08D)
                    )
                }
            },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    if (primaryIp != null) {
                        Text(
                            text = str.debugPcHint(primaryIp.second),
                            style = MaterialTheme.typography.labelSmall,
                            color = Color(0xFFB7F397)
                        )
                    }
                    Surface(
                        shape = RoundedCornerShape(14.dp),
                        color = Color(0xFF0B0F0A),
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(290.dp)
                    ) {
                        Column(
                            modifier = Modifier
                                .fillMaxSize()
                                .verticalScroll(scroll)
                                .padding(10.dp)
                        ) {
                            val txt = if (debugLines.isEmpty()) str.debugEmpty else debugLines.joinToString("\n")
                            Text(
                                text = txt,
                                fontFamily = FontFamily.Monospace,
                                fontSize = 10.sp,
                                lineHeight = 13.sp,
                                color = Color(0xFFD8E6D2)
                            )
                        }
                    }
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(8.dp)
                    ) {
                        Button(
                            onClick = {
                                val cm = context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                                cm.setPrimaryClip(ClipData.newPlainText("ZekamDebug", DebugLog.exportFullText()))
                                Toast.makeText(context, str.logCopiedToast, Toast.LENGTH_SHORT).show()
                            },
                            shape = CircleShape,
                            colors = ButtonDefaults.buttonColors(
                                containerColor = Color(0xFFB7F397),
                                contentColor = Color(0xFF0E2D04)
                            ),
                            modifier = Modifier.weight(1f)
                        ) {
                            Text(str.copyLogBtn, fontSize = 12.sp)
                        }
                        OutlinedButton(
                            onClick = { DebugLog.clear() },
                            shape = CircleShape
                        ) {
                            Text(str.clearBtn, fontSize = 11.sp, color = Color(0xFFCFD8CA))
                        }
                    }
                }
            },
            confirmButton = {
                TextButton(onClick = { showDebug = false }) {
                    Text(str.closeBtn, color = Color(0xFFB7F397))
                }
            }
        )
    }

    if (showHelp) {
        AlertDialog(
            onDismissRequest = { showHelp = false },
            shape = RoundedCornerShape(28.dp),
            containerColor = cs.surfaceContainerHigh,
            title = {
                Text(str.helpTitle, style = MaterialTheme.typography.titleMedium)
            },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Text(str.helpUsb, style = MaterialTheme.typography.bodySmall, color = cs.onSurfaceVariant)
                    Text(str.helpWifi, style = MaterialTheme.typography.bodySmall, color = cs.onSurfaceVariant)
                    Text(str.helpOled, style = MaterialTheme.typography.bodySmall, color = cs.onSurfaceVariant)
                }
            },
            confirmButton = {
                TextButton(onClick = { showHelp = false }) {
                    Text(str.gotItBtn)
                }
            }
        )
    }
}

@Composable
private fun UpdateChipButton(progress: Int?, label: String, onClick: () -> Unit) {
    Surface(
        shape = CircleShape,
        color = Color(0xFFB7F397),
        modifier = Modifier
            .height(26.dp)
            .clip(CircleShape)
            .clickable(onClick = onClick)
    ) {
        Box(
            contentAlignment = Alignment.Center,
            modifier = Modifier.padding(horizontal = 10.dp)
        ) {
            Text(
                text = if (progress != null) "$progress%" else label,
                style = MaterialTheme.typography.labelSmall,
                color = Color(0xFF0E2D04)
            )
        }
    }
}

@Composable
private fun DebugChipButton(label: String, onClick: () -> Unit) {
    Surface(
        shape = CircleShape,
        color = Color(0xFF2D4724),
        modifier = Modifier
            .height(26.dp)
            .clip(CircleShape)
            .clickable(onClick = onClick)
    ) {
        Box(
            contentAlignment = Alignment.Center,
            modifier = Modifier.padding(horizontal = 9.dp)
        ) {
            Text(
                text = label,
                style = MaterialTheme.typography.labelSmall,
                color = Color(0xFFD8FAC2)
            )
        }
    }
}

@Composable
private fun LangChipButton(code: String, onClick: () -> Unit) {
    val cs = MaterialTheme.colorScheme
    Surface(
        shape = CircleShape,
        color = cs.surfaceContainerHighest,
        modifier = Modifier
            .height(26.dp)
            .clip(CircleShape)
            .clickable(onClick = onClick)
    ) {
        Box(
            contentAlignment = Alignment.Center,
            modifier = Modifier.padding(horizontal = 8.dp)
        ) {
            Text(
                text = code,
                style = MaterialTheme.typography.labelSmall,
                color = cs.primary
            )
        }
    }
}

@Composable
private fun HelpIconButton(onClick: () -> Unit) {
    val cs = MaterialTheme.colorScheme
    Surface(
        shape = CircleShape,
        color = cs.surfaceContainerHighest,
        modifier = Modifier
            .size(26.dp)
            .clip(CircleShape)
            .clickable(onClick = onClick)
    ) {
        Box(contentAlignment = Alignment.Center) {
            Text(
                text = "?",
                style = MaterialTheme.typography.labelMedium,
                color = cs.primary
            )
        }
    }
}

@Composable
private fun ViewfinderPane(
    state: CameraViewModel.CameraSettings,
    showPreview: Boolean,
    primaryIp: Pair<String, String>?,
    backLenses: List<LensInfo>,
    onSelectLens: (LensInfo) -> Unit,
    modifier: Modifier = Modifier
) {
    val cs = MaterialTheme.colorScheme
    Surface(
        shape = RoundedCornerShape(24.dp),
        color = if (showPreview && state.isStreaming) Color.Black else cs.surfaceContainerHigh,
        modifier = modifier
    ) {
        Box(modifier = Modifier.fillMaxSize()) {
            if (showPreview && state.isStreaming) {
                AndroidView(
                    factory = { ctx ->
                        TextureView(ctx).apply {
                            surfaceTextureListener = object : TextureView.SurfaceTextureListener {
                                private var activeSurf: Surface? = null
                                private var decoder: LocalH264PreviewDecoder? = null
                                override fun onSurfaceTextureAvailable(st: SurfaceTexture, w: Int, h: Int) {
                                    val sz = state.resolution.size
                                    val surf = Surface(st)
                                    activeSurf = surf
                                    decoder = LocalH264PreviewDecoder(surf, sz.width, sz.height).also { it.start() }
                                }
                                override fun onSurfaceTextureSizeChanged(st: SurfaceTexture, w: Int, h: Int) {}
                                override fun onSurfaceTextureDestroyed(st: SurfaceTexture): Boolean {
                                    decoder?.stop()
                                    decoder = null
                                    activeSurf?.release()
                                    activeSurf = null
                                    return true
                                }
                                override fun onSurfaceTextureUpdated(st: SurfaceTexture) {}
                            }
                        }
                    },
                    modifier = Modifier.fillMaxSize()
                )
            } else {
                // Clean minimalist dark status canvas (matching PC Zekam idle card!)
                Column(
                    modifier = Modifier
                        .align(Alignment.Center)
                        .padding(bottom = 26.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(8.dp)
                ) {
                    ZekamLogoMark(modifier = Modifier.size(44.dp))
                    if (primaryIp != null) {
                        Surface(shape = CircleShape, color = cs.surfaceContainerHighest) {
                            Row(
                                modifier = Modifier.padding(horizontal = 12.dp, vertical = 5.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(6.dp)
                            ) {
                                Text(
                                    text = primaryIp.second,
                                    style = MaterialTheme.typography.titleSmall,
                                    color = cs.onSurface
                                )
                                Text(
                                    text = primaryIp.first,
                                    style = MaterialTheme.typography.labelSmall,
                                    color = cs.primary
                                )
                            }
                        }
                    } else {
                        Surface(shape = CircleShape, color = cs.surfaceContainerHighest) {
                            Row(
                                modifier = Modifier.padding(horizontal = 12.dp, vertical = 5.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(6.dp)
                            ) {
                                Icon(
                                    Icons.Rounded.Usb,
                                    contentDescription = null,
                                    tint = cs.primary,
                                    modifier = Modifier.size(14.dp)
                                )
                                Text(
                                    text = "USB",
                                    style = MaterialTheme.typography.labelMedium,
                                    color = cs.onSurface
                                )
                            }
                        }
                    }
                }
            }

            // Top-left compact IP pill when live preview is active
            if (showPreview && state.isStreaming && primaryIp != null) {
                Surface(
                    shape = CircleShape,
                    color = Color(0xAA111315),
                    modifier = Modifier
                        .align(Alignment.TopStart)
                        .padding(10.dp)
                ) {
                    Text(
                        text = primaryIp.second,
                        style = MaterialTheme.typography.labelSmall,
                        color = Color(0xFFE3E5E8),
                        modifier = Modifier.padding(horizontal = 10.dp, vertical = 4.dp)
                    )
                }
            }

            // Floating Pixel Camera Lens Pill Bar (0.6× | 1× | 2× | 3×) at bottom-center!
            if (backLenses.isNotEmpty() && state.facing == "back") {
                Surface(
                    shape = CircleShape,
                    color = Color(0xCC111315),
                    modifier = Modifier
                        .align(Alignment.BottomCenter)
                        .padding(bottom = 10.dp)
                ) {
                    Row(
                        modifier = Modifier.padding(horizontal = 4.dp, vertical = 3.dp),
                        horizontalArrangement = Arrangement.spacedBy(3.dp),
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        backLenses.forEach { lens ->
                            val selected = state.activeLensId == lens.id ||
                                kotlin.math.abs(state.zoom - lens.zoom) < 0.08f
                            val bg by animateColorAsState(
                                targetValue = if (selected) cs.primary else Color.Transparent,
                                label = "lensBg"
                            )
                            val fg = if (selected) cs.onPrimary else Color(0xFFC2C7CF)
                            Box(
                                modifier = Modifier
                                    .clip(CircleShape)
                                    .background(bg)
                                    .clickable { onSelectLens(lens) }
                                    .padding(horizontal = 11.dp, vertical = 5.dp),
                                contentAlignment = Alignment.Center
                            ) {
                                Text(
                                    text = lens.label,
                                    style = MaterialTheme.typography.labelMedium,
                                    color = fg,
                                    maxLines = 1
                                )
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun StatusPill(isStreaming: Boolean, str: ZekamStrings) {
    val cs = MaterialTheme.colorScheme
    val pillBg by animateColorAsState(
        targetValue = if (isStreaming) cs.primaryContainer else cs.surfaceContainerHighest,
        label = "statusBg"
    )
    val pillFg = if (isStreaming) cs.onPrimaryContainer else cs.onSurfaceVariant
    Surface(shape = CircleShape, color = pillBg) {
        Row(
            modifier = Modifier.padding(horizontal = 10.dp, vertical = 5.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(5.dp)
        ) {
            Box(
                modifier = Modifier
                    .size(7.dp)
                    .clip(CircleShape)
                    .background(if (isStreaming) Color(0xFFB7F397) else cs.outline)
            )
            Text(
                text = if (isStreaming) str.statusLive else str.statusIdle,
                style = MaterialTheme.typography.labelSmall,
                color = pillFg
            )
        }
    }
}

@Composable
private fun StreamPowerButton(
    isStreaming: Boolean,
    str: ZekamStrings,
    onClick: () -> Unit,
    height: androidx.compose.ui.unit.Dp
) {
    val cs = MaterialTheme.colorScheme
    val btnBg by animateColorAsState(
        targetValue = if (isStreaming) cs.errorContainer else cs.primary,
        label = "powerBg"
    )
    val btnFg = if (isStreaming) cs.onErrorContainer else cs.onPrimary
    Button(
        onClick = onClick,
        shape = CircleShape,
        contentPadding = PaddingValues(horizontal = 16.dp, vertical = 0.dp),
        colors = ButtonDefaults.buttonColors(containerColor = btnBg, contentColor = btnFg),
        modifier = Modifier
            .fillMaxWidth()
            .height(height)
    ) {
        Icon(
            imageVector = if (isStreaming) Icons.Rounded.Stop else Icons.Rounded.PlayArrow,
            contentDescription = null,
            modifier = Modifier.size(19.dp)
        )
        Spacer(Modifier.width(6.dp))
        Text(
            text = if (isStreaming) str.stopBtn else str.startBtn,
            style = MaterialTheme.typography.labelLarge,
            fontSize = 14.sp
        )
    }
}

@Composable
private fun QualityFpsRow(
    state: CameraViewModel.CameraSettings,
    onSelectRes: (CameraViewModel.StreamResolution) -> Unit,
    onSelectFps: (Int) -> Unit,
    chipHeight: androidx.compose.ui.unit.Dp
) {
    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically
    ) {
        CameraViewModel.StreamResolution.entries.forEach { res ->
            CompactChip(
                selected = state.resolution == res,
                label = res.label,
                height = chipHeight,
                modifier = Modifier.weight(1f),
                onClick = { onSelectRes(res) }
            )
        }
        CompactChip(
            selected = state.fps == 60,
            label = "60",
            height = chipHeight,
            modifier = Modifier.weight(0.68f),
            onClick = { onSelectFps(60) }
        )
        CompactChip(
            selected = state.fps == 30,
            label = "30",
            height = chipHeight,
            modifier = Modifier.weight(0.68f),
            onClick = { onSelectFps(30) }
        )
    }
}

@Composable
private fun CompactZoomBar(
    state: CameraViewModel.CameraSettings,
    label: String,
    onZoomChange: (Float) -> Unit
) {
    val cs = MaterialTheme.colorScheme
    Column(verticalArrangement = Arrangement.spacedBy(0.dp)) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically
        ) {
            Text(label, style = MaterialTheme.typography.labelMedium, color = cs.onSurfaceVariant)
            Text(
                text = "${String.format("%.1f", state.zoom)}×",
                style = MaterialTheme.typography.labelMedium,
                color = cs.primary
            )
        }
        Slider(
            value = state.zoom.coerceIn(state.zoomMin, state.zoomMax),
            onValueChange = onZoomChange,
            valueRange = state.zoomMin..state.zoomMax.coerceAtLeast(state.zoomMin + 0.1f),
            modifier = Modifier.height(30.dp)
        )
    }
}

@Composable
private fun ActionDockRow(
    state: CameraViewModel.CameraSettings,
    showPreview: Boolean,
    str: ZekamStrings,
    onSwitchFacing: () -> Unit,
    onToggleTorch: () -> Unit,
    onTogglePreview: () -> Unit,
    onBlackout: () -> Unit,
    tileHeight: androidx.compose.ui.unit.Dp
) {
    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(7.dp)
    ) {
        val isFront = state.facing == "front"
        CompactActionTile(
            icon = Icons.Rounded.Cameraswitch,
            label = if (isFront) str.frontLabel else str.backLabel,
            active = isFront,
            height = tileHeight,
            modifier = Modifier.weight(1f),
            onClick = onSwitchFacing
        )
        CompactActionTile(
            icon = if (state.isFlashEnabled) Icons.Rounded.FlashOn else Icons.Rounded.FlashOff,
            label = str.lightLabel,
            active = state.isFlashEnabled,
            height = tileHeight,
            modifier = Modifier.weight(1f),
            onClick = onToggleTorch
        )
        CompactActionTile(
            icon = if (showPreview) Icons.Rounded.Visibility else Icons.Rounded.VisibilityOff,
            label = str.previewLabel,
            active = showPreview,
            height = tileHeight,
            modifier = Modifier.weight(1f),
            onClick = onTogglePreview
        )
        CompactActionTile(
            icon = Icons.Rounded.Bedtime,
            label = str.screenLabel,
            active = false,
            height = tileHeight,
            modifier = Modifier.weight(1f),
            onClick = onBlackout
        )
    }
}

@Composable
private fun CompactChip(
    selected: Boolean,
    label: String,
    height: androidx.compose.ui.unit.Dp,
    modifier: Modifier = Modifier,
    onClick: () -> Unit
) {
    val cs = MaterialTheme.colorScheme
    val bg by animateColorAsState(
        targetValue = if (selected) cs.primaryContainer else cs.surfaceContainerHighest,
        label = "chipBg"
    )
    val fg = if (selected) cs.onPrimaryContainer else cs.onSurfaceVariant

    Surface(
        shape = CircleShape,
        color = bg,
        modifier = modifier
            .height(height)
            .clip(CircleShape)
            .clickable(onClick = onClick)
    ) {
        Box(contentAlignment = Alignment.Center) {
            Text(
                text = label,
                style = MaterialTheme.typography.labelMedium,
                color = fg,
                maxLines = 1
            )
        }
    }
}

@Composable
private fun CompactActionTile(
    icon: ImageVector,
    label: String,
    active: Boolean,
    height: androidx.compose.ui.unit.Dp,
    modifier: Modifier = Modifier,
    onClick: () -> Unit
) {
    val cs = MaterialTheme.colorScheme
    val bg by animateColorAsState(
        targetValue = if (active) cs.primaryContainer else cs.surfaceContainerHigh,
        label = "tileBg"
    )
    val fg = if (active) cs.onPrimaryContainer else cs.onSurface

    Surface(
        shape = RoundedCornerShape(18.dp),
        color = bg,
        modifier = modifier
            .height(height)
            .clip(RoundedCornerShape(18.dp))
            .clickable(onClick = onClick)
    ) {
        Column(
            verticalArrangement = Arrangement.Center,
            horizontalAlignment = Alignment.CenterHorizontally,
            modifier = Modifier.padding(4.dp)
        ) {
            Icon(icon, contentDescription = label, tint = fg, modifier = Modifier.size(18.dp))
            Spacer(Modifier.height(2.dp))
            Text(
                text = label,
                style = MaterialTheme.typography.labelSmall,
                color = fg,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                fontSize = 10.sp
            )
        }
    }
}

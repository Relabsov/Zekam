package com.soubhagyajit.awa.ui.theme

import android.os.Build
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext

private val PixelMaterialDarkScheme = darkColorScheme(
    primary = Color(0xFFD3E3FD),
    onPrimary = Color(0xFF08274B),
    primaryContainer = Color(0xFF1F3B63),
    onPrimaryContainer = Color(0xFFD3E3FD),
    secondary = Color(0xFFC2C7CF),
    onSecondary = Color(0xFF2B3137),
    secondaryContainer = Color(0xFF2D333B),
    onSecondaryContainer = Color(0xFFE2E7EF),
    background = Color(0xFF111315),
    onBackground = Color(0xFFE3E5E8),
    surface = Color(0xFF111315),
    onSurface = Color(0xFFE3E5E8),
    surfaceVariant = Color(0xFF26292E),
    onSurfaceVariant = Color(0xFF9EA4AE),
    surfaceContainer = Color(0xFF181A1E),
    surfaceContainerHigh = Color(0xFF1F2227),
    surfaceContainerHighest = Color(0xFF2A2E35),
    errorContainer = Color(0xFF5C1D24),
    onErrorContainer = Color(0xFFFFDAD8),
    outline = Color(0xFF6F757E)
)

@Composable
fun AWATheme(
    darkTheme: Boolean = true,
    dynamicColor: Boolean = true,
    content: @Composable () -> Unit
) {
    val colorScheme = if (dynamicColor && Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
        dynamicDarkColorScheme(LocalContext.current)
    } else {
        PixelMaterialDarkScheme
    }

    MaterialTheme(
        colorScheme = colorScheme,
        typography = Typography,
        content = content
    )
}

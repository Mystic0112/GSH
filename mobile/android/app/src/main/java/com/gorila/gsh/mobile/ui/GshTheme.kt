package com.gorila.gsh.mobile.ui

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import com.gorila.gsh.mobile.R

private val Hanken = FontFamily(Font(R.font.font_hanken))
private val Montserrat = FontFamily(Font(R.font.font_montserrat))
private val JetBrains = FontFamily(Font(R.font.font_jetbrains))
private val GshTypography = Typography().let { base ->
    base.copy(
        bodyLarge = base.bodyLarge.copy(fontFamily = Hanken),
        bodyMedium = base.bodyMedium.copy(fontFamily = Hanken),
        bodySmall = base.bodySmall.copy(fontFamily = JetBrains),
        titleLarge = base.titleLarge.copy(fontFamily = Montserrat, fontWeight = FontWeight.SemiBold),
        titleMedium = base.titleMedium.copy(fontFamily = Montserrat, fontWeight = FontWeight.SemiBold),
        headlineSmall = base.headlineSmall.copy(fontFamily = Montserrat, fontWeight = FontWeight.SemiBold),
    )
}

private val GshDark = darkColorScheme(
    primary = Color(0xFFC9D3D6), onPrimary = Color(0xFF161819),
    secondary = Color(0xFF3FB868), onSecondary = Color(0xFF161819),
    background = Color(0xFF161819), onBackground = Color(0xFFF1F5F9),
    surface = Color(0xFF1E2122), onSurface = Color(0xFFF1F5F9),
    surfaceVariant = Color(0xFF262A2B), onSurfaceVariant = Color(0xFFA3ACAE),
    outline = Color(0xFF3A4042), error = Color(0xFFE5484D),
)

private val GshLight = lightColorScheme(
    primary = Color(0xFF434B4D), onPrimary = Color(0xFFFFFFFF),
    secondary = Color(0xFF2E9E54), onSecondary = Color(0xFFFFFFFF),
    background = Color(0xFFE3E7E8), onBackground = Color(0xFF1A1A1A),
    surface = Color(0xFFEDF0F1), onSurface = Color(0xFF1A1A1A),
    surfaceVariant = Color(0xFFF8FAFA), onSurfaceVariant = Color(0xFF4A5456),
    outline = Color(0xFFBEC5C8), error = Color(0xFFD32F2F),
)

object GshColors {
    val darkBackground = Color(0xFF161819)
    val darkPanel = Color(0xFF1E2122)
    val darkPanel2 = Color(0xFF262A2B)
    val darkPanel3 = Color(0xFF2F3435)
    val darkBorder = Color(0xFF2A2E2F)
    val darkBorder2 = Color(0xFF3A4042)
    val darkText2 = Color(0xFFA3ACAE)
    val darkText3 = Color(0xFF7A8588)
    val darkWarn = Color(0xFFE0A33A)
    val darkOnline = Color(0xFF3FB868)
}

@Composable
fun GshTheme(dark: Boolean = true, content: @Composable () -> Unit) {
    MaterialTheme(colorScheme = if (dark) GshDark else GshLight, typography = GshTypography, content = content)
}

package dev.livtvee.tv.ui.theme

import android.content.Context
import android.provider.Settings
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.Typography
import androidx.tv.material3.darkColorScheme

/** True when the user turned animations off (Settings → Accessibility → Remove animations). */
val LocalReduceMotion = staticCompositionLocalOf { false }

fun reduceMotion(context: Context): Boolean =
    Settings.Global.getFloat(context.contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f) == 0f

/** Motion duration in ms, or 0 under reduced motion. */
@Composable
fun motionMs(ms: Int): Int = if (LocalReduceMotion.current) 0 else ms

private val colors = darkColorScheme(
    primary = Tok.Accent,
    onPrimary = Tok.Ink,
    secondary = Tok.Primary,
    background = Tok.Bg,
    onBackground = Tok.Text,
    surface = Tok.Card,
    onSurface = Tok.Text,
    onSurfaceVariant = Tok.Text2,
    error = Tok.LiveRed,
)

private val typography = Typography(
    displaySmall = TextStyle(fontFamily = Tok.Inter, fontWeight = FontWeight.Bold, fontSize = Tok.FsDisplay),
    titleLarge = TextStyle(fontFamily = Tok.Inter, fontWeight = FontWeight.SemiBold, fontSize = Tok.FsTitle),
    titleMedium = TextStyle(fontFamily = Tok.Inter, fontWeight = FontWeight.SemiBold, fontSize = Tok.FsBody),
    bodyLarge = TextStyle(fontFamily = Tok.Inter, fontSize = Tok.FsBody),
    bodyMedium = TextStyle(fontFamily = Tok.Inter, fontSize = Tok.FsSmall),
    labelLarge = TextStyle(fontFamily = Tok.Inter, fontWeight = FontWeight.SemiBold, fontSize = Tok.FsSmall),
    labelSmall = TextStyle(fontFamily = Tok.Inter, fontSize = Tok.FsMicro),
)

@Composable
fun LivTveeTheme(content: @Composable () -> Unit) {
    val context = LocalContext.current
    val reduce = remember { reduceMotion(context) }
    CompositionLocalProvider(LocalReduceMotion provides reduce) {
        MaterialTheme(colorScheme = colors, typography = typography, content = content)
    }
}

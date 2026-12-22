package dev.livtvee.tv.ui.components

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ShaderBrush
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.Text
import coil3.compose.AsyncImage
import dev.livtvee.tv.core.Channel
import dev.livtvee.tv.core.Provider
import dev.livtvee.tv.core.fnvHex
import dev.livtvee.tv.ui.theme.Tok

/** The desktop's ambient backdrop palettes (theme.rs `ambient_backdrop_shape`): two glows on near-black. */
private val palettes = listOf(
    Color(30, 78, 150) to Color(20, 96, 86),
    Color(56, 62, 150) to Color(28, 80, 128),
    Color(20, 96, 124) to Color(26, 62, 104),
    Color(86, 54, 136) to Color(34, 66, 124),
    Color(36, 92, 140) to Color(24, 100, 72),
)

/**
 * A calm two-glow gradient picked from [seed] (the channel id), so each channel keeps its own
 * colour, as on the desktop. Clip the shape before this, so the glow follows the rounded corners.
 */
fun Modifier.ambientBackdrop(seed: String): Modifier = drawBehind {
    val (a, b) = palettes[java.lang.Long.remainderUnsigned(java.lang.Long.parseUnsignedLong(fnvHex(seed), 16), palettes.size.toLong()).toInt()]
    // A solid base: a gradient between two near-identical darks shows as wide vertical bands.
    drawRect(Color(15, 17, 25))
    drawDithered(
        Brush.radialGradient(
            listOf(a.copy(alpha = 0.82f), a.copy(alpha = 0.25f), Color.Transparent),
            center = Offset(size.width * 0.84f, size.height * 0.28f),
            radius = maxOf(size.width, size.height) * 0.75f,
        ),
    )
    drawDithered(
        Brush.radialGradient(
            listOf(b.copy(alpha = 0.45f), Color.Transparent),
            center = Offset(size.width * 0.98f, size.height),
            radius = size.width * 0.5f,
        ),
    )
}

/** Fills the area with [brush], dithered, so soft dark glows don't show steps (banding). */
private fun DrawScope.drawDithered(brush: Brush) = drawIntoCanvas { canvas ->
    val paint = android.graphics.Paint().apply {
        shader = (brush as ShaderBrush).createShader(size)
        isDither = true
    }
    canvas.nativeCanvas.drawRect(0f, 0f, size.width, size.height, paint)
}

/** Regional-indicator emoji for a two-letter region code ("IN" → 🇮🇳); null when there isn't one. */
fun flagEmoji(region: String): String? {
    val code = region.trim().uppercase().let { if (it == "UK") "GB" else it }
    if (code.length != 2 || !code.all { it in 'A'..'Z' }) return null
    return code.map { String(Character.toChars(0x1F1E6 + (it - 'A'))) }.joinToString("")
}

@Composable
private fun MicroPill(text: String, bg: Color, fg: Color, lead: (@Composable () -> Unit)? = null) {
    Row(
        Modifier.clip(RoundedCornerShape(6.dp)).background(bg).padding(horizontal = 6.dp, vertical = 2.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        lead?.invoke()
        Text(text, color = fg, fontSize = 10.sp, fontWeight = FontWeight.Bold, fontFamily = Tok.Inter, maxLines = 1)
    }
}

/** Country flag with its code ("🇮🇳 IN"), as on the desktop cards. */
@Composable
fun FlagBadge(region: String) {
    val flag = flagEmoji(region) ?: return
    MicroPill(region.uppercase(), Color(0xDA10141E), Tok.Text) { Text(flag, fontSize = 11.sp) }
}

@Composable
fun HdBadge() = MicroPill("HD", Color(0xDA0C2A22), Tok.Green)

@Composable
fun DrmBadge() = MicroPill("DRM", Color(0xD7372F12), Tok.Amber)

@Composable
fun LiveBadge() = MicroPill("LIVE", Tok.LiveRed, Color.White) {
    Box(Modifier.size(5.dp).clip(CircleShape).background(Color.White))
}

/** The badges a channel shows: flag (Samsung), then HD or DRM. */
@Composable
fun ChannelBadges(ch: Channel, modifier: Modifier = Modifier) {
    Row(modifier, horizontalArrangement = Arrangement.spacedBy(5.dp), verticalAlignment = Alignment.CenterVertically) {
        if (ch.provider == Provider.SamsungTvPlus) FlagBadge(ch.regionOrLang)
        if (ch.isHd) HdBadge() else if (ch.isDrm) DrmBadge()
    }
}

/**
 * Square channel artwork, as the desktop's `paint_square_artwork_tile`: square Samsung art fills
 * the tile; other logos sit on the channel's ambient backdrop. Initials while nothing loaded.
 */
@Composable
fun ChannelArt(ch: Channel, modifier: Modifier = Modifier, corner: Dp = Tok.RL, plain: Boolean = false) {
    var aspect by remember(ch.logoUrl) { mutableFloatStateOf(0f) }
    val fullBleed = ch.provider == Provider.SamsungTvPlus && aspect > 0f && kotlin.math.abs(aspect - 1f) <= 0.16f
    // [plain]: a logo floating on the page (the featured area), without its own tile behind it.
    val tile = !fullBleed && !plain
    Box(
        modifier
            .clip(RoundedCornerShape(corner))
            .then(if (tile) Modifier.ambientBackdrop(ch.id).background(Color(0x8A080A0F)) else Modifier),
        contentAlignment = Alignment.Center,
    ) {
        if (aspect == 0f || !fullBleed) {
            if (aspect == 0f) {
                Text(
                    initials(ch.name),
                    style = MaterialTheme.typography.titleLarge,
                    color = Tok.Primary.copy(alpha = 0.86f),
                )
            }
        }
        if (ch.logoUrl.isNotEmpty()) {
            AsyncImage(
                model = ch.logoUrl,
                contentDescription = null,
                contentScale = if (fullBleed) ContentScale.Crop else ContentScale.Fit,
                onSuccess = { s ->
                    val sz = s.painter.intrinsicSize
                    aspect = if (sz.height > 0f) sz.width / sz.height else 1f
                },
                modifier = if (fullBleed) {
                    Modifier.fillMaxSize()
                } else {
                    Modifier.fillMaxSize(if (plain) 0.86f else 0.72f).clip(RoundedCornerShape(if (plain) 10.dp else 6.dp))
                },
            )
        }
    }
}

private fun initials(name: String): String =
    name.split(' ', '-', '_').filter { it.isNotBlank() }.take(2).joinToString("") { it.first().uppercase() }.ifEmpty { "TV" }

/** A thin progress bar (programme elapsed). */
@Composable
fun ProgressLine(progress: Float, modifier: Modifier = Modifier, height: Dp = 4.dp) {
    Box(modifier.height(height).clip(RoundedCornerShape(height / 2)).background(Tok.SurfaceBright)) {
        Box(Modifier.fillMaxWidth(progress.coerceIn(0f, 1f)).height(height).background(Tok.Accent))
    }
}

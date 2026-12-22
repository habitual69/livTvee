package dev.livtvee.tv.ui.components

import android.graphics.Bitmap
import android.util.LruCache
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.unit.Dp
import androidx.core.graphics.scale
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.Text
import coil3.SingletonImageLoader
import coil3.compose.LocalPlatformContext
import coil3.request.ImageRequest
import coil3.request.SuccessResult
import coil3.request.allowHardware
import coil3.toBitmap
import dev.livtvee.tv.core.Channel
import dev.livtvee.tv.ui.theme.Tok
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min

/**
 * How a logo is drawn, worked out once from its pixels so every source looks the same:
 * - [Kind.Solid]: the logo has a plain background; the tile takes that colour, so the logo's
 *   background runs edge to edge (no box inside a box).
 * - [Kind.Clear]: a transparent logo (JioTV); it sits on the standard tile, light when the logo
 *   itself is dark.
 * - [Kind.Art]: busy edges (a photo, full artwork); it fills the tile.
 * [content] is the part of the image that holds the logo (empty margins trimmed), as fractions.
 */
data class LogoInfo(val kind: Kind, val background: Color, val left: Float, val top: Float, val right: Float, val bottom: Float) {
    enum class Kind { Solid, Clear, Art }
}

/** The standard tile behind transparent logos, and the light one for dark logos. */
private val ClearTile = Color(0xFF262833)
private val LightTile = Color(0xFFECECF0)

private val infoCache = LruCache<String, LogoInfo>(4000)

/**
 * A channel's logo as a tile of any shape: the same treatment and the same optical size on
 * every page (cards, Up Next, the featured area, the guide, the player).
 */
@Composable
fun LogoTile(ch: Channel, modifier: Modifier = Modifier, corner: Dp = Tok.RL) {
    val ctx = LocalPlatformContext.current
    var logo by remember(ch.logoUrl) { mutableStateOf<Loaded?>(null) }
    var failed by remember(ch.logoUrl) { mutableStateOf(ch.logoUrl.isEmpty()) }
    LaunchedEffect(ch.logoUrl) {
        if (ch.logoUrl.isEmpty()) return@LaunchedEffect
        val req = ImageRequest.Builder(ctx).data(ch.logoUrl).allowHardware(false).size(LOGO_PX).build()
        val bmp = (SingletonImageLoader.get(ctx).execute(req) as? SuccessResult)?.image?.toBitmap()
        if (bmp == null) {
            failed = true
            return@LaunchedEffect
        }
        val info = infoCache.get(ch.logoUrl) ?: withContext(Dispatchers.Default) { analyse(bmp) }.also { infoCache.put(ch.logoUrl, it) }
        // A tiny copy, stretched, makes a soft wash of the artwork's colours for the margins.
        val wash = if (info.kind == LogoInfo.Kind.Art) bmp.scale(6, 6).asImageBitmap() else null
        logo = Loaded(bmp.asImageBitmap(), info, wash)
    }

    val info = logo?.info
    Box(
        modifier
            .clip(RoundedCornerShape(corner))
            .background(info?.background ?: ClearTile),
        contentAlignment = Alignment.Center,
    ) {
        val current = logo
        if (current == null) {
            if (failed) Text(initials(ch.name), style = MaterialTheme.typography.titleLarge, color = Tok.Primary.copy(alpha = 0.86f))
        } else {
            val (img, li, wash) = current
            Canvas(Modifier.fillMaxSize()) {
                val w = size.width
                val h = size.height
                val sx = (li.left * img.width).toInt()
                val sy = (li.top * img.height).toInt()
                val sw = max(1, ((li.right - li.left) * img.width).toInt())
                val sh = max(1, ((li.bottom - li.top) * img.height).toInt())
                val fill = max(w / sw, h / sh)
                val fit = min(w / sw, h / sh)
                // Artwork fills the tile when only a little is cropped (up to a sixth each way);
                // otherwise it is shown whole on its own edge colour, so no text is cut off.
                if (li.kind == LogoInfo.Kind.Art && fill / fit <= 1.34f) {
                    val scale = fill
                    val cw = (w / scale).toInt().coerceAtMost(sw)
                    val chh = (h / scale).toInt().coerceAtMost(sh)
                    drawImage(
                        img,
                        srcOffset = IntOffset(sx + (sw - cw) / 2, sy + (sh - chh) / 2),
                        srcSize = IntSize(cw, chh),
                        dstSize = IntSize(w.toInt(), h.toInt()),
                        filterQuality = FilterQuality.High,
                    )
                } else {
                    // The trimmed logo, fitted to the same box on every tile (artwork: the tile).
                    val m = min(w, h)
                    val art = li.kind == LogoInfo.Kind.Art
                    if (art && wash != null) {
                        drawImage(wash, srcSize = IntSize(wash.width, wash.height), dstSize = IntSize(w.toInt(), h.toInt()), filterQuality = FilterQuality.Low)
                        drawRect(Color.Black.copy(alpha = 0.35f))
                    }
                    val boxW = if (art) w else min(w * 0.74f, m * 1.35f)
                    val boxH = if (art) h else m * 0.56f
                    val scale = min(boxW / sw, boxH / sh)
                    val dw = sw * scale
                    val dh = sh * scale
                    drawImage(
                        img,
                        srcOffset = IntOffset(sx, sy),
                        srcSize = IntSize(sw, sh),
                        dstOffset = IntOffset(((w - dw) / 2).toInt(), ((h - dh) / 2).toInt()),
                        dstSize = IntSize(dw.toInt(), dh.toInt()),
                        filterQuality = FilterQuality.High,
                    )
                }
            }
        }
    }
}

private const val LOGO_PX = 320

private data class Loaded(val image: ImageBitmap, val info: LogoInfo, val wash: ImageBitmap?)

/** Works out [LogoInfo] from a logo's pixels (a small copy is enough). */
internal fun analyse(src: Bitmap): LogoInfo {
    val s = 96
    val b = src.scale(s, max(1, s * src.height / max(1, src.width)))
    val w = b.width
    val h = b.height
    val px = IntArray(w * h).also { b.getPixels(it, 0, w, 0, 0, w, h) }
    fun a(c: Int) = c ushr 24
    fun r(c: Int) = (c shr 16) and 0xFF
    fun g(c: Int) = (c shr 8) and 0xFF
    fun bl(c: Int) = c and 0xFF

    // The border ring: is it transparent, one plain colour, or busy?
    val ring = ArrayList<Int>()
    for (x in 0 until w) { ring += px[x]; ring += px[(h - 1) * w + x] }
    for (y in 0 until h) { ring += px[y * w]; ring += px[y * w + w - 1] }
    val clear = ring.count { a(it) < 60 } > ring.size * 0.6
    if (clear) {
        val bounds = bounds(w, h) { i -> a(px[i]) > 40 }
        // A dark logo on a dark tile disappears: give it the light tile.
        // Light tile only when the logo has (almost) no light parts, or those would vanish.
        var n = 0
        var light = 0
        for (c in px) {
            if (a(c) > 128) {
                n++
                if (0.2126 * r(c) + 0.7152 * g(c) + 0.0722 * bl(c) > 150) light++
            }
        }
        val dark = n > 0 && light < n * 0.04
        return LogoInfo(LogoInfo.Kind.Clear, if (dark) LightTile else ClearTile, bounds[0], bounds[1], bounds[2], bounds[3])
    }
    val opaque = ring.filter { a(it) >= 60 }
    val mr = opaque.sumOf { r(it) } / opaque.size
    val mg = opaque.sumOf { g(it) } / opaque.size
    val mb = opaque.sumOf { bl(it) } / opaque.size
    fun dist(c: Int) = abs(r(c) - mr) + abs(g(c) - mg) + abs(bl(c) - mb)
    val plain = opaque.count { dist(it) < 36 } > opaque.size * 0.85
    if (!plain) return LogoInfo(LogoInfo.Kind.Art, Color(mr, mg, mb), 0f, 0f, 1f, 1f)
    val bounds = bounds(w, h) { i -> a(px[i]) > 40 && dist(px[i]) > 56 }
    return LogoInfo(LogoInfo.Kind.Solid, Color(mr, mg, mb), bounds[0], bounds[1], bounds[2], bounds[3])
}

/** The box (as fractions, with a hair of margin) around the pixels where [inside] is true. */
private inline fun bounds(w: Int, h: Int, inside: (Int) -> Boolean): FloatArray {
    var x0 = w
    var y0 = h
    var x1 = -1
    var y1 = -1
    for (y in 0 until h) for (x in 0 until w) {
        if (inside(y * w + x)) {
            if (x < x0) x0 = x
            if (x > x1) x1 = x
            if (y < y0) y0 = y
            if (y > y1) y1 = y
        }
    }
    if (x1 < 0) return floatArrayOf(0f, 0f, 1f, 1f)
    val pad = 0.01f
    return floatArrayOf(
        (x0.toFloat() / w - pad).coerceAtLeast(0f),
        (y0.toFloat() / h - pad).coerceAtLeast(0f),
        ((x1 + 1).toFloat() / w + pad).coerceAtMost(1f),
        ((y1 + 1).toFloat() / h + pad).coerceAtMost(1f),
    )
}

internal fun initials(name: String): String =
    name.split(' ', '-', '_').filter { it.isNotBlank() }.take(2).joinToString("") { it.first().uppercase() }.ifEmpty { "TV" }

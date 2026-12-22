package dev.livtvee.tv.ui.components

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Favorite
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.sp
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.tv.material3.Border
import androidx.tv.material3.Card
import androidx.tv.material3.CardDefaults
import androidx.tv.material3.Glow
import androidx.tv.material3.Icon
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.Text
import dev.livtvee.tv.core.Channel
import dev.livtvee.tv.core.EpgProgram
import dev.livtvee.tv.ui.theme.Tok

/**
 * The desktop's square channel card: the artwork is the card (it lifts and glows on focus, no
 * outline), with the flag and HD/DRM badges on it and the name and what's on now below.
 */
@Composable
fun ChannelCard(
    channel: Channel,
    subtitle: String?,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    onLongClick: (() -> Unit)? = null,
    favorite: Boolean = false,
    /** Null fills the parent (a grid cell). */
    width: Dp? = CardWidth,
    focusKey: String = channel.id,
) {
    var focused by remember { mutableStateOf(false) }
    Column(modifier.then(if (width != null) Modifier.width(width) else Modifier.fillMaxWidth()), verticalArrangement = Arrangement.spacedBy(Tok.SpS)) {
        Card(
            onClick = onClick,
            onLongClick = onLongClick,
            modifier = Modifier.fillMaxWidth().aspectRatio(16f / 9f).rememberFocus(focusKey).onFocusChanged { focused = it.isFocused },
            shape = CardDefaults.shape(RoundedCornerShape(Tok.RL)),
            colors = CardDefaults.colors(containerColor = Color.Transparent, focusedContainerColor = Color.Transparent),
            scale = CardDefaults.scale(focusedScale = CardLift),
            border = CardDefaults.border(border = Border.None, focusedBorder = Border.None, pressedBorder = Border.None),
            glow = CardDefaults.glow(glow = Glow.None, focusedGlow = LiftShadow),
        ) {
            Box(Modifier.fillMaxSize()) {
                ChannelArt(channel, Modifier.fillMaxSize())
                ChannelBadges(channel, Modifier.align(Alignment.BottomStart).padding(Tok.SpS))
                if (favorite) {
                    Icon(
                        Icons.Filled.Favorite,
                        contentDescription = "Favourite",
                        tint = Tok.LiveRed,
                        modifier = Modifier.align(Alignment.TopEnd).padding(Tok.SpS).size(16.dp),
                    )
                }
                FocusSheen(focused)
            }
        }
        // The Apple TV "Top Charts" caption: the channel number large and grey, the name and
        // what's on beside it.
        Row(Modifier.padding(horizontal = 2.dp), verticalAlignment = Alignment.CenterVertically) {
            channel.channelNo?.let {
                Text(
                    "$it",
                    fontFamily = Tok.Inter,
                    fontWeight = FontWeight.SemiBold,
                    fontSize = if (it >= 1000) 26.sp else 32.sp,
                    lineHeight = 34.sp,
                    color = if (focused) Tok.Text2 else Tok.Muted,
                    maxLines = 1,
                    modifier = Modifier.padding(end = 10.dp),
                )
            }
            Column(Modifier.weight(1f)) {
                Text(
                    channel.name,
                    style = MaterialTheme.typography.titleSmall,
                    color = if (focused) Color.White else Tok.Text,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    subtitle?.takeIf { it.isNotBlank() } ?: channel.group.ifBlank { channel.provider.label },
                    style = MaterialTheme.typography.bodySmall,
                    color = Tok.Muted,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}

/** "Up Next": a 16:9 card, as in the tvOS TV app, with the show's progress across its foot. */
@Composable
fun WideChannelCard(
    channel: Channel,
    now: EpgProgram?,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    focusKey: String = "wide:" + channel.id,
) {
    val nowMs = System.currentTimeMillis()
    var focused by remember { mutableStateOf(false) }
    Column(modifier.width(WideCardWidth), verticalArrangement = Arrangement.spacedBy(Tok.SpS)) {
        Card(
            onClick = onClick,
            modifier = Modifier.fillMaxWidth().aspectRatio(16f / 9f).rememberFocus(focusKey).onFocusChanged { focused = it.isFocused },
            shape = CardDefaults.shape(RoundedCornerShape(Tok.RL)),
            colors = CardDefaults.colors(containerColor = Color.Transparent, focusedContainerColor = Color.Transparent),
            scale = CardDefaults.scale(focusedScale = CardLift),
            border = CardDefaults.border(border = Border.None, focusedBorder = Border.None, pressedBorder = Border.None),
            glow = CardDefaults.glow(glow = Glow.None, focusedGlow = LiftShadow),
        ) {
            Box(Modifier.fillMaxSize()) {
                ChannelArt(channel, Modifier.fillMaxSize(), corner = 0.dp)
                if (now != null) {
                    Box(
                        Modifier
                            .align(Alignment.BottomCenter)
                            .fillMaxWidth()
                            .height(36.dp)
                            .background(Brush.verticalGradient(listOf(Color.Transparent, Color(0xB3000000)))),
                    )
                    ProgressLine(
                        now.progressAt(nowMs),
                        Modifier.align(Alignment.BottomCenter).fillMaxWidth().padding(horizontal = Tok.SpM, vertical = 10.dp),
                        height = 3.dp,
                    )
                }
                FocusSheen(focused)
            }
        }
        Column(Modifier.padding(horizontal = 2.dp)) {
            Text(
                now?.title ?: channel.name,
                style = MaterialTheme.typography.titleSmall,
                color = if (focused) Color.White else Tok.Text,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                if (now != null) "${channel.name} · ${((now.endMs - nowMs).coerceAtLeast(0) / 60_000)} min left" else channel.name,
                style = MaterialTheme.typography.bodySmall,
                color = Tok.Text2,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

val WideCardWidth = 232.dp

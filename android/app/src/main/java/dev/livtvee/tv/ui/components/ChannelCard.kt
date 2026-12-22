package dev.livtvee.tv.ui.components

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.style.TextOverflow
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
    width: Dp = CardWidth,
) {
    var focused by remember { mutableStateOf(false) }
    Column(modifier.width(width), verticalArrangement = Arrangement.spacedBy(Tok.SpS)) {
        Card(
            onClick = onClick,
            onLongClick = onLongClick,
            modifier = Modifier.fillMaxWidth().aspectRatio(1f).onFocusChanged { focused = it.isFocused },
            shape = CardDefaults.shape(RoundedCornerShape(Tok.RL)),
            colors = CardDefaults.colors(containerColor = Color.Transparent, focusedContainerColor = Color.Transparent),
            scale = CardDefaults.scale(focusedScale = 1.08f),
            border = CardDefaults.border(border = Border.None, focusedBorder = Border.None, pressedBorder = Border.None),
            glow = CardDefaults.glow(glow = Glow.None, focusedGlow = Glow(Tok.Accent.copy(alpha = 0.30f), 16.dp)),
        ) {
            Box(Modifier.fillMaxSize()) {
                ChannelArt(channel, Modifier.fillMaxSize())
                ChannelBadges(channel, Modifier.align(Alignment.BottomStart).padding(Tok.SpS))
                channel.channelNo?.let {
                    Text(
                        "$it",
                        style = MaterialTheme.typography.labelSmall,
                        color = Tok.Text,
                        modifier = Modifier.align(Alignment.TopStart).padding(Tok.SpS),
                    )
                }
                if (favorite) {
                    Icon(
                        Icons.Filled.Favorite,
                        contentDescription = "Favourite",
                        tint = Tok.LiveRed,
                        modifier = Modifier.align(Alignment.TopEnd).padding(Tok.SpS).size(16.dp),
                    )
                }
            }
        }
        Column(Modifier.padding(horizontal = 2.dp)) {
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
                color = Tok.Text2,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

/** "Continue watching": a wide card with the artwork, the show on now and its progress. */
@Composable
fun WideChannelCard(
    channel: Channel,
    now: EpgProgram?,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val nowMs = System.currentTimeMillis()
    Card(
        onClick = onClick,
        modifier = modifier.width(248.dp).height(76.dp),
        shape = CardDefaults.shape(RoundedCornerShape(Tok.RL)),
        colors = CardDefaults.colors(containerColor = Tok.Card, focusedContainerColor = Tok.SurfaceBright),
        scale = CardDefaults.scale(focusedScale = 1.05f),
        border = CardDefaults.border(border = Border.None, focusedBorder = Border.None, pressedBorder = Border.None),
        glow = CardDefaults.glow(glow = Glow.None, focusedGlow = Glow(Tok.Accent.copy(alpha = 0.26f), 14.dp)),
    ) {
        Row(Modifier.fillMaxSize().padding(10.dp), horizontalArrangement = Arrangement.spacedBy(Tok.SpM), verticalAlignment = Alignment.CenterVertically) {
            ChannelArt(channel, Modifier.size(56.dp), corner = Tok.RM)
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(3.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(channel.name, style = MaterialTheme.typography.bodySmall, color = Tok.Text2, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                    if (now != null) {
                        Text("${((now.endMs - nowMs).coerceAtLeast(0) / 60_000)}m left", style = MaterialTheme.typography.labelSmall, color = Tok.Dim)
                    }
                }
                Text(now?.title ?: channel.name, style = MaterialTheme.typography.titleSmall, color = Tok.Text, maxLines = 1, overflow = TextOverflow.Ellipsis)
                if (now != null) ProgressLine(now.progressAt(nowMs), Modifier.fillMaxWidth(), height = 3.dp)
            }
        }
    }
}

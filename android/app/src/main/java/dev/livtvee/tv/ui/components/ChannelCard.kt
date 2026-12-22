package dev.livtvee.tv.ui.components

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.tv.material3.Border
import androidx.tv.material3.Card
import androidx.tv.material3.CardDefaults
import androidx.tv.material3.Glow
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.Text
import coil3.compose.AsyncImage
import dev.livtvee.tv.core.Channel
import dev.livtvee.tv.ui.theme.Tok

/**
 * A channel tile. Focus shows as lift (scale) and a soft white glow, never an outline,
 * the same rule as the desktop app's cards.
 */
@Composable
fun ChannelCard(
    channel: Channel,
    subtitle: String?,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    onLongClick: (() -> Unit)? = null,
) {
    Card(
        onClick = onClick,
        onLongClick = onLongClick,
        modifier = modifier.width(172.dp),
        shape = CardDefaults.shape(RoundedCornerShape(Tok.RM)),
        colors = CardDefaults.colors(containerColor = Tok.Card, focusedContainerColor = Tok.Popover),
        scale = CardDefaults.scale(focusedScale = 1.07f),
        border = CardDefaults.border(border = Border.None, focusedBorder = Border.None, pressedBorder = Border.None),
        glow = CardDefaults.glow(glow = Glow.None, focusedGlow = Glow(Tok.Accent.copy(alpha = 0.32f), 18.dp)),
    ) {
        Column {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .aspectRatio(16f / 9f)
                    .background(Brush.verticalGradient(listOf(Tok.SurfaceBright, Tok.Surface))),
                contentAlignment = Alignment.Center,
            ) {
                if (channel.logoUrl.isNotEmpty()) {
                    AsyncImage(
                        model = channel.logoUrl,
                        contentDescription = null,
                        contentScale = ContentScale.Fit,
                        modifier = Modifier.fillMaxSize().padding(horizontal = 28.dp, vertical = 16.dp),
                    )
                } else {
                    Text(
                        channel.name.take(2).uppercase(),
                        style = MaterialTheme.typography.titleLarge,
                        color = Tok.Text2,
                    )
                }
                channel.channelNo?.let {
                    Text(
                        "$it",
                        style = MaterialTheme.typography.labelSmall,
                        color = Tok.Text2,
                        modifier = Modifier.align(Alignment.TopStart).padding(Tok.SpS),
                    )
                }
            }
            Column(Modifier.padding(horizontal = Tok.SpM, vertical = Tok.SpS + 2.dp)) {
                Text(
                    channel.name,
                    style = MaterialTheme.typography.titleMedium,
                    color = Tok.Text,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    subtitle ?: channel.group,
                    style = MaterialTheme.typography.bodyMedium,
                    color = Tok.Text2,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}

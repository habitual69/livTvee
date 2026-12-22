package dev.livtvee.tv.ui.components

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.unit.dp
import androidx.tv.material3.Glow
import dev.livtvee.tv.ui.theme.Tok
import dev.livtvee.tv.ui.theme.motionMs

/** tvOS focus: the focused card grows by a tenth and floats on a soft shadow (below). */
const val CardLift = 1.1f

/** The shadow under a focused card; never an outline. */
val LiftShadow = Glow(Color.Black.copy(alpha = 0.6f), 24.dp)

/**
 * The light sheen tvOS draws across a focused card, from its top-left corner. Place it last inside
 * the card: the card clips it to its rounded outline, so the corners stay round.
 */
@Composable
fun FocusSheen(focused: Boolean, modifier: Modifier = Modifier) {
    val a by animateFloatAsState(if (focused) 1f else 0f, tween(motionMs(Tok.MotionBase)), label = "sheen")
    if (a > 0f) {
        Box(
            modifier
                .fillMaxSize()
                .graphicsLayer { alpha = a }
                .background(
                    Brush.linearGradient(
                        0f to Color.White.copy(alpha = 0.22f),
                        0.42f to Color.White.copy(alpha = 0.05f),
                        0.6f to Color.Transparent,
                    ),
                ),
        )
    }
}

/** Requests focus, ignoring the case where the target isn't laid out yet. */
fun FocusRequester.tryFocus() {
    try {
        requestFocus()
    } catch (_: IllegalStateException) {
        // Not attached yet; focus stays where it is.
    }
}

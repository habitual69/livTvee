package dev.livtvee.tv.ui.components

import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.livtvee.tv.ui.theme.LocalReduceMotion
import dev.livtvee.tv.ui.theme.Tok

/** A thin rotating arc; it holds still when animations are off. */
@Composable
fun ActivityIndicator(modifier: Modifier = Modifier, size: Dp = 40.dp) {
    val still = LocalReduceMotion.current
    val angle = if (still) {
        0f
    } else {
        rememberInfiniteTransition(label = "spin").animateFloat(
            initialValue = 0f,
            targetValue = 360f,
            animationSpec = infiniteRepeatable(tween(900, easing = LinearEasing), RepeatMode.Restart),
            label = "angle",
        ).value
    }
    Canvas(modifier.size(size)) {
        val w = size.toPx() * 0.09f
        drawArc(Tok.Surface, 0f, 360f, false, style = Stroke(w))
        drawArc(Tok.Accent, angle, 90f, false, style = Stroke(w, cap = StrokeCap.Round))
    }
}

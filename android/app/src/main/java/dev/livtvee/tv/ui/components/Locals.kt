package dev.livtvee.tv.ui.components

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

/** False while the tab bar is being browsed: pages then leave focus on the bar, as on tvOS. */
val LocalPageAutoFocus = compositionLocalOf { true }

/** Room the tab bar takes at the top of every page; it shrinks while the bar is hidden. */
val LocalTopInset = compositionLocalOf { 0.dp }

/** Focuses [target] once the page has laid out, unless the tab bar is being browsed. */
@Composable
fun AutoFocus(target: FocusRequester, key: Any? = Unit) {
    val allowed = LocalPageAutoFocus.current
    LaunchedEffect(key) {
        if (allowed) {
            withFrameNanos { }
            target.tryFocus()
        }
    }
}


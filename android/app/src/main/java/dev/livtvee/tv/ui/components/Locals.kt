package dev.livtvee.tv.ui.components

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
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


/**
 * Remembers which card of a page had focus last, so returning from the player (or from the
 * sidebar) lands on that card, not the top of the page. One per page; see [rememberFocus].
 */
class FocusMemory {
    private val requesters = HashMap<String, FocusRequester>()
    var last: String? = null
        internal set

    internal fun requester(key: String): FocusRequester = requesters.getOrPut(key) { FocusRequester() }

    internal fun forget(key: String, r: FocusRequester) {
        if (requesters[key] === r) requesters.remove(key)
    }

    /** Focuses the remembered card; false when there is none or it isn't on screen any more. */
    fun restore(): Boolean {
        val r = last?.let(requesters::get) ?: return false
        return try {
            r.requestFocus()
        } catch (_: IllegalStateException) {
            false
        }
    }
}

val LocalFocusMemory = staticCompositionLocalOf { FocusMemory() }

/** Marks a card for [FocusMemory]: [key] must be unique on the page (row name + channel id). */
fun Modifier.rememberFocus(key: String): Modifier = composed {
    val mem = LocalFocusMemory.current
    val r = remember(mem, key) { mem.requester(key) }
    DisposableEffect(mem, key) { onDispose { mem.forget(key, r) } }
    focusRequester(r).onFocusChanged { if (it.isFocused) mem.last = key }
}

package dev.livtvee.tv.ui.components

import androidx.compose.ui.focus.FocusRequester

/** Requests focus, ignoring the case where the target isn't laid out yet. */
fun FocusRequester.tryFocus() {
    try {
        requestFocus()
    } catch (_: IllegalStateException) {
        // Not attached yet; focus stays where it is.
    }
}

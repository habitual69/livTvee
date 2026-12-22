package dev.livtvee.tv.ui.components

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.foundation.text.input.setTextAndPlaceCursorAtEnd
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.tv.material3.Border
import androidx.tv.material3.Button
import androidx.tv.material3.ExperimentalTvMaterial3Api
import androidx.tv.material3.ButtonDefaults
import androidx.tv.material3.FilterChip
import androidx.tv.material3.FilterChipDefaults
import androidx.tv.material3.ListItem
import androidx.tv.material3.ListItemDefaults
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.Switch
import androidx.tv.material3.SwitchDefaults
import androidx.tv.material3.Text
import dev.livtvee.tv.ui.theme.Tok

/** True while a text field has focus, so number keys type instead of tuning a channel. */
object TextFocus {
    var active by mutableStateOf(false)
}

/** tvOS material buttons: translucent at rest, solid white with dark text when focused. */
@Composable
fun hudButtonColors() = ButtonDefaults.colors(
    containerColor = Tok.Material,
    contentColor = Tok.Text,
    focusedContainerColor = Tok.Accent,
    focusedContentColor = Tok.Ink,
)

@Composable
fun AppButton(text: String, onClick: () -> Unit, modifier: Modifier = Modifier) {
    Button(onClick = onClick, modifier = modifier, colors = hudButtonColors(), scale = ButtonDefaults.scale(focusedScale = 1.06f)) { Text(text) }
}

/** A sideways row of choices (category, region, time); the chosen one is filled. */
@OptIn(ExperimentalTvMaterial3Api::class)
@Composable
fun <T> ChoiceRow(
    options: List<T>,
    selected: T,
    label: (T) -> String,
    onSelect: (T) -> Unit,
    modifier: Modifier = Modifier,
) {
    LazyRow(
        modifier = modifier,
        contentPadding = PaddingValues(horizontal = Tok.SafeH, vertical = Tok.SpXs),
        horizontalArrangement = androidx.compose.foundation.layout.Arrangement.spacedBy(Tok.SpS),
    ) {
        items(options, key = { label(it) }) { o ->
            FilterChip(
                selected = o == selected,
                onClick = { onSelect(o) },
                colors = FilterChipDefaults.colors(
                    containerColor = Tok.Material,
                    contentColor = Tok.Text2,
                    focusedContainerColor = Tok.Accent,
                    focusedContentColor = Tok.Ink,
                    selectedContainerColor = Tok.SurfaceBright,
                    selectedContentColor = Tok.Text,
                    focusedSelectedContainerColor = Tok.Accent,
                    focusedSelectedContentColor = Tok.Ink,
                ),
                border = FilterChipDefaults.border(
                    border = Border.None,
                    focusedBorder = Border.None,
                    pressedBorder = Border.None,
                    selectedBorder = Border.None,
                    disabledBorder = Border.None,
                    focusedSelectedBorder = Border.None,
                    focusedDisabledBorder = Border.None,
                    pressedSelectedBorder = Border.None,
                    selectedDisabledBorder = Border.None,
                    focusedSelectedDisabledBorder = Border.None,
                ),
            ) { Text(label(o)) }
        }
    }
}

@Composable
private fun rowColors() = ListItemDefaults.colors(
    containerColor = Tok.Card,
    contentColor = Tok.Text,
    focusedContainerColor = Tok.Accent,
    focusedContentColor = Tok.Ink,
    selectedContainerColor = Tok.SurfaceBright,
    selectedContentColor = Tok.Text,
)

/** A settings row: a title, an optional line under it and an optional value on the right. */
@Composable
fun SettingRow(
    title: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    detail: String? = null,
    value: String? = null,
) {
    ListItem(
        selected = false,
        onClick = onClick,
        modifier = modifier,
        colors = rowColors(),
        shape = ListItemDefaults.shape(RoundedCornerShape(Tok.RM)),
        headlineContent = { Text(title) },
        supportingContent = detail?.let { { Text(it) } },
        trailingContent = value?.let { { Text(it, style = MaterialTheme.typography.bodyMedium) } },
    )
}

/** A settings row with an on/off switch; OK on the row flips it. */
@Composable
fun SwitchRow(
    title: String,
    checked: Boolean,
    onChange: (Boolean) -> Unit,
    modifier: Modifier = Modifier,
    detail: String? = null,
) {
    ListItem(
        selected = false,
        onClick = { onChange(!checked) },
        modifier = modifier,
        colors = rowColors(),
        shape = ListItemDefaults.shape(RoundedCornerShape(Tok.RM)),
        headlineContent = { Text(title) },
        supportingContent = detail?.let { { Text(it) } },
        trailingContent = {
            Switch(
                checked = checked,
                onCheckedChange = null,
                colors = SwitchDefaults.colors(
                    checkedThumbColor = Tok.Ink,
                    checkedTrackColor = Tok.Green,
                    uncheckedThumbColor = Tok.Text2,
                    uncheckedTrackColor = Tok.SurfaceBright,
                    uncheckedBorderColor = Tok.SurfaceBright,
                    checkedBorderColor = Tok.Green,
                ),
            )
        },
    )
}

/**
 * A text field for the remote: OK opens the TV keyboard. Focus fills it like a button; the
 * caret and text stay visible on the white fill.
 */
@Composable
fun TextInput(
    value: String,
    onChange: (String) -> Unit,
    placeholder: String,
    modifier: Modifier = Modifier,
    keyboard: KeyboardType = KeyboardType.Text,
    onDone: () -> Unit = {},
) {
    var focused by remember { mutableStateOf(false) }
    val state = rememberTextFieldState(value)
    // Typing reports up; a value set from outside (voice search) comes back down.
    LaunchedEffect(state) { snapshotFlow { state.text.toString() }.collect { onChange(it) } }
    LaunchedEffect(value) { if (value != state.text.toString()) state.setTextAndPlaceCursorAtEnd(value) }
    BasicTextField(
        state = state,
        lineLimits = TextFieldLineLimits.SingleLine,
        textStyle = MaterialTheme.typography.bodyLarge.copy(color = if (focused) Tok.Ink else Tok.Text),
        cursorBrush = SolidColor(if (focused) Tok.Ink else Tok.Text),
        keyboardOptions = KeyboardOptions(keyboardType = keyboard, imeAction = ImeAction.Done),
        onKeyboardAction = { onDone() },
        modifier = modifier.onFocusChanged {
            focused = it.isFocused
            TextFocus.active = it.isFocused
        },
        decorator = { inner ->
            Box(
                Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(Tok.RM))
                    .background(if (focused) Tok.Accent else Tok.Surface)
                    .padding(horizontal = Tok.SpL, vertical = Tok.SpM),
            ) {
                if (state.text.isEmpty()) {
                    Text(placeholder, style = MaterialTheme.typography.bodyLarge, color = if (focused) Tok.Ink.copy(alpha = 0.6f) else Tok.Dim)
                }
                inner()
            }
        },
    )
}

/** A short line of text shown where a list would be (empty states). */
@Composable
fun EmptyNote(text: String, modifier: Modifier = Modifier) {
    Text(
        text,
        style = MaterialTheme.typography.bodyLarge,
        color = Tok.Text2,
        modifier = modifier.padding(horizontal = Tok.SafeH, vertical = Tok.SpL),
    )
}

/** Channel cards are 16:9, like the Apple TV app's rows. */
val CardWidth = 200.dp

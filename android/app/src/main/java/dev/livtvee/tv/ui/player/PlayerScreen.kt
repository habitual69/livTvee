package dev.livtvee.tv.ui.player

import android.view.KeyEvent as AndroidKey
import androidx.activity.compose.BackHandler
import androidx.annotation.OptIn
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.focusable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.nativeKeyCode
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.type
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.media3.common.util.UnstableApi
import androidx.media3.ui.AspectRatioFrameLayout
import androidx.media3.ui.PlayerView
import androidx.tv.material3.Button
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.Text
import androidx.compose.foundation.layout.width
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.Icons
import androidx.tv.material3.Icon
import androidx.tv.material3.LocalContentColor
import androidx.tv.material3.ClickableSurfaceDefaults
import androidx.tv.material3.Surface
import androidx.compose.ui.window.Dialog
import dev.livtvee.tv.core.Provider
import dev.livtvee.tv.ui.components.ChannelArt
import dev.livtvee.tv.app.AppViewModel
import dev.livtvee.tv.core.Channel
import dev.livtvee.tv.core.EpgProgram
import dev.livtvee.tv.core.Quality
import dev.livtvee.tv.playback.PlayerHost
import dev.livtvee.tv.ui.components.ActivityIndicator
import dev.livtvee.tv.ui.components.hudButtonColors
import dev.livtvee.tv.ui.components.tryFocus
import dev.livtvee.tv.ui.theme.Tok
import dev.livtvee.tv.ui.theme.motionMs
import kotlinx.coroutines.delay
import java.text.DateFormat
import java.util.Date

private val timeFormat: DateFormat = DateFormat.getTimeInstance(DateFormat.SHORT)
private fun hhmm(ms: Long) = timeFormat.format(Date(ms))

/**
 * The full-screen player. With the HUD hidden: Up/Down or CH+/CH- change channel, OK shows the
 * HUD, Back leaves. With the HUD shown, the remote moves between its buttons and Back hides it.
 */
@OptIn(UnstableApi::class)
@Composable
fun PlayerScreen(vm: AppViewModel) {
    val channel by vm.current.collectAsStateWithLifecycle()
    val state by vm.player.state.collectAsStateWithLifecycle()
    val settings by vm.settings.collectAsStateWithLifecycle()
    vm.epg.collectAsStateWithLifecycle().value // recompose when the guide arrives
    val sleep by vm.sleep.collectAsStateWithLifecycle()
    val sleepAt by vm.sleepAt.collectAsStateWithLifecycle()

    var hud by remember { mutableStateOf(true) }
    var poke by remember { mutableIntStateOf(0) }
    var fill by remember { mutableStateOf(false) }
    var audioMenu by remember { mutableStateOf(false) }
    val rootFocus = remember { FocusRequester() }
    val hudFocus = remember { FocusRequester() }

    // The HUD shows on every channel change and hides itself after a quiet spell.
    LaunchedEffect(channel?.id) {
        hud = true
        poke++
    }
    LaunchedEffect(hud, poke, audioMenu) {
        // The HUD stays while the audio list is open.
        if (hud && !audioMenu) {
            delay(6000)
            hud = false
        }
    }
    LaunchedEffect(hud) {
        if (hud) hudFocus.tryFocus() else rootFocus.tryFocus()
    }

    BackHandler {
        if (hud) hud = false else vm.closePlayer()
    }

    Box(
        Modifier
            .fillMaxSize()
            .background(Color.Black)
            .focusRequester(rootFocus)
            .focusable()
            .onPreviewKeyEvent { e ->
                if (e.type != KeyEventType.KeyDown) return@onPreviewKeyEvent false
                poke++
                when (e.key.nativeKeyCode) {
                    AndroidKey.KEYCODE_CHANNEL_UP -> { vm.zap(1); true }
                    AndroidKey.KEYCODE_CHANNEL_DOWN -> { vm.zap(-1); true }
                    AndroidKey.KEYCODE_DPAD_UP -> if (!hud) { vm.zap(1); true } else false
                    AndroidKey.KEYCODE_DPAD_DOWN -> if (!hud) { vm.zap(-1); true } else false
                    AndroidKey.KEYCODE_DPAD_CENTER, AndroidKey.KEYCODE_ENTER, AndroidKey.KEYCODE_DPAD_LEFT,
                    AndroidKey.KEYCODE_DPAD_RIGHT, AndroidKey.KEYCODE_INFO, AndroidKey.KEYCODE_MENU,
                    -> if (!hud) { hud = true; true } else false
                    else -> false
                }
            },
    ) {
        AndroidView(
            factory = { ctx ->
                PlayerView(ctx).apply {
                    useController = false
                    keepScreenOn = true
                    setShutterBackgroundColor(android.graphics.Color.BLACK)
                    player = vm.player.player
                }
            },
            update = {
                it.resizeMode = if (fill) AspectRatioFrameLayout.RESIZE_MODE_ZOOM else AspectRatioFrameLayout.RESIZE_MODE_FIT
            },
            modifier = Modifier.fillMaxSize(),
        )

        val ch = channel
        if (ch != null && state.status == PlayerHost.Status.Buffering) TuningCard(ch, Modifier.align(Alignment.Center))
        if (ch != null && state.status == PlayerHost.Status.Error) {
            ErrorCard(state.error ?: "This channel isn't playing right now.", vm::retryOrNothing, Modifier.align(Alignment.Center))
        }

        AnimatedVisibility(
            visible = hud && ch != null,
            enter = fadeIn(tween(motionMs(Tok.MotionBase))) + slideInVertically(tween(motionMs(Tok.MotionBase))) { it / 4 },
            exit = fadeOut(tween(motionMs(Tok.MotionFast))) + slideOutVertically(tween(motionMs(Tok.MotionFast))) { it / 4 },
            modifier = Modifier.align(Alignment.BottomCenter),
        ) {
            if (ch != null) {
                val (now, next) = vm.nowAndNext(ch.id)
                Hud(
                    channel = ch,
                    now = now,
                    next = next,
                    state = state,
                    quality = settings.preferredQuality,
                    favorite = ch.id in settings.favorites,
                    fill = fill,
                    firstButton = hudFocus,
                    onAudio = { audioMenu = true },
                    onQuality = { vm.setQuality(it) },
                    onFill = { fill = !fill },
                    onFavorite = { vm.toggleFavorite(ch) },
                    sleepLabel = sleepLabel(sleep, sleepAt),
                    onSleep = vm::cycleSleep,
                    onCaptions = { vm.player.setCaptions(!state.captionsOn) },
                )
            }
        }
    }

    if (audioMenu && state.audioTracks.size > 1) {
        AudioPicker(
            tracks = state.audioTracks,
            onPick = { idx ->
                vm.player.selectAudio(idx)
                audioMenu = false
                poke++
            },
            onDismiss = {
                audioMenu = false
                poke++
            },
        )
    }
}

/** A JioTV stream link expires, so that is asked for again; others just reload. */
private fun AppViewModel.retryOrNothing() {
    val ch = current.value
    if (ch?.provider == Provider.JioTv) play(ch) else player.retry()
}

/** "Sleep: Off", then the minutes left once a timer runs. */
private fun sleepLabel(sleep: AppViewModel.Sleep, at: Long?): String {
    if (sleep == AppViewModel.Sleep.Off || at == null) return "Sleep: Off"
    val left = ((at - System.currentTimeMillis()) / 60_000).coerceAtLeast(0) + 1
    return if (sleep == AppViewModel.Sleep.EndOfProgramme) "Sleep: end of show" else "Sleep: $left min"
}

@Composable
private fun TuningCard(ch: Channel, modifier: Modifier) {
    Column(modifier, horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(Tok.SpL)) {
        // The loader tile from the design spec: 112 dp, radius 24.
        ChannelArt(ch, Modifier.size(112.dp), corner = 24.dp)
        ActivityIndicator(size = 44.dp)
        Text(ch.name, style = MaterialTheme.typography.titleLarge, color = Tok.Text)
    }
}

@Composable
private fun ErrorCard(message: String, onRetry: () -> Unit, modifier: Modifier) {
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { focus.tryFocus() }
    Column(
        modifier
            .clip(RoundedCornerShape(Tok.RL))
            .background(Tok.Popover)
            .padding(Tok.Sp2xl),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(Tok.SpL),
    ) {
        Text(message, style = MaterialTheme.typography.titleMedium, color = Tok.Text)
        Text("Press Up or Down for another channel.", style = MaterialTheme.typography.bodyMedium, color = Tok.Text2)
        Button(onClick = onRetry, modifier = Modifier.focusRequester(focus), colors = hudButtonColors()) { Text("Try again") }
    }
}


@Composable
private fun Hud(
    channel: Channel,
    now: EpgProgram?,
    next: EpgProgram?,
    state: PlayerHost.State,
    quality: Quality,
    favorite: Boolean,
    fill: Boolean,
    firstButton: FocusRequester,
    onAudio: () -> Unit,
    onQuality: (Quality) -> Unit,
    onFill: () -> Unit,
    onFavorite: () -> Unit,
    sleepLabel: String,
    onSleep: () -> Unit,
    onCaptions: () -> Unit,
) {
    Box(
        Modifier
            .fillMaxWidth()
            .background(Brush.verticalGradient(listOf(Color.Transparent, Color(0xCC000000))))
            .padding(bottom = Tok.SafeV + Tok.SpL, top = Tok.Sp3xl),
        contentAlignment = Alignment.BottomCenter,
    ) {
        // The desktop rule: the HUD panel is 70 % of the width.
        Column(
            Modifier
                .fillMaxWidth(0.7f)
                .clip(RoundedCornerShape(Tok.RL))
                .background(Tok.Popover)
                .padding(Tok.SpXl),
            verticalArrangement = Arrangement.spacedBy(Tok.SpL),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Tok.SpXl)) {
                ChannelArt(channel, Modifier.size(96.dp, 54.dp), corner = Tok.RM)
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(Tok.SpXs)) {
                    Text(channel.name, style = MaterialTheme.typography.titleLarge, color = Tok.Text, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    val facts = listOfNotNull(
                        channel.channelNo?.let { "CH $it" },
                        channel.provider.label,
                        state.videoHeight.takeIf { it > 0 }?.let { "${it}p" },
                    )
                    Text(facts.joinToString(" · "), style = MaterialTheme.typography.bodyMedium, color = Tok.Text2)
                }
                Text(hhmm(System.currentTimeMillis()), style = MaterialTheme.typography.titleLarge, color = Tok.Text)
            }
            if (now != null) {
                Column(verticalArrangement = Arrangement.spacedBy(Tok.SpS)) {
                    Row {
                        Text(now.title, style = MaterialTheme.typography.titleMedium, color = Tok.Text, modifier = Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
                        Text("${hhmm(now.startMs)} – ${hhmm(now.endMs)}", style = MaterialTheme.typography.bodyMedium, color = Tok.Text2)
                    }
                    Box(Modifier.fillMaxWidth().height(4.dp).clip(RoundedCornerShape(2.dp)).background(Tok.SurfaceBright)) {
                        Box(Modifier.fillMaxWidth(now.progressAt(System.currentTimeMillis())).height(4.dp).background(Tok.Accent))
                    }
                    if (next != null) {
                        Text("Next at ${hhmm(next.startMs)}: ${next.title}", style = MaterialTheme.typography.bodyMedium, color = Tok.Text2, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                }
            }
            // Scrolls sideways when the buttons don't all fit; focus keeps the chosen one in view.
            Row(
                Modifier.offset(x = -Tok.SpS).horizontalScroll(rememberScrollState()).padding(horizontal = Tok.SpS),
                horizontalArrangement = Arrangement.spacedBy(Tok.SpM),
            ) {
                Button(onClick = onFavorite, modifier = Modifier.focusRequester(firstButton), colors = hudButtonColors()) {
                    Text(if (favorite) "In Favourites" else "Add to Favourites")
                }
                Button(onClick = { onQuality(Quality.entries[(quality.ordinal + 1) % Quality.entries.size]) }, colors = hudButtonColors()) {
                    Text("Quality: ${quality.label}")
                }
                Button(onClick = onFill, colors = hudButtonColors()) { Text(if (fill) "Fill" else "Fit") }
                if (state.audioTracks.size > 1) {
                    val cur = state.audioTracks.indexOfFirst { it.selected }.coerceAtLeast(0)
                    Button(onClick = onAudio, colors = hudButtonColors()) {
                        Text("Audio: ${state.audioTracks[cur].label}")
                    }
                }
                if (state.hasCaptions) {
                    Button(onClick = onCaptions, colors = hudButtonColors()) { Text(if (state.captionsOn) "Captions: On" else "Captions: Off") }
                }
                Button(onClick = onSleep, colors = hudButtonColors()) { Text(sleepLabel) }
            }
        }
    }
}

/**
 * The audio list: every track the channel offers (language and format), the playing one ticked.
 * Many JioTV channels carry several languages, e.g. sports commentary.
 */
@Composable
private fun AudioPicker(tracks: List<PlayerHost.AudioTrack>, onPick: (Int) -> Unit, onDismiss: () -> Unit) {
    val first = remember { FocusRequester() }
    LaunchedEffect(Unit) { first.tryFocus() }
    Dialog(onDismissRequest = onDismiss) {
        Column(
            Modifier
                .width(360.dp)
                .clip(RoundedCornerShape(Tok.RL + 6.dp))
                .background(Tok.Popover)
                .padding(Tok.SpL),
            verticalArrangement = Arrangement.spacedBy(Tok.SpXs),
        ) {
            Text("Audio", style = MaterialTheme.typography.titleLarge, color = Tok.Text, modifier = Modifier.padding(start = Tok.SpS, bottom = Tok.SpS))
            val chosen = tracks.indexOfFirst { it.selected }.coerceAtLeast(0)
            tracks.forEachIndexed { i, t ->
                Surface(
                    onClick = { onPick(t.index) },
                    modifier = Modifier.fillMaxWidth().then(if (i == chosen) Modifier.focusRequester(first) else Modifier),
                    shape = ClickableSurfaceDefaults.shape(RoundedCornerShape(Tok.RM)),
                    scale = ClickableSurfaceDefaults.scale(focusedScale = 1.02f),
                    colors = ClickableSurfaceDefaults.colors(
                        containerColor = Color.Transparent,
                        contentColor = Tok.Text,
                        focusedContainerColor = Tok.Accent,
                        focusedContentColor = Tok.Ink,
                    ),
                ) {
                    Row(Modifier.padding(horizontal = Tok.SpM, vertical = 10.dp), verticalAlignment = Alignment.CenterVertically) {
                        Column(Modifier.weight(1f)) {
                            Text(t.label, style = MaterialTheme.typography.titleSmall)
                            if (t.detail.isNotEmpty()) {
                                Text(t.detail, style = MaterialTheme.typography.bodySmall, color = LocalContentColor.current.copy(alpha = 0.7f))
                            }
                        }
                        if (t.selected) Icon(Icons.Filled.Check, contentDescription = "Playing", modifier = Modifier.size(20.dp))
                    }
                }
            }
        }
    }
}

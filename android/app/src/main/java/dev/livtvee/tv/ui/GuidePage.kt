package dev.livtvee.tv.ui

import android.view.KeyEvent as AndroidKey
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.nativeKeyCode
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.tv.material3.ClickableSurfaceDefaults
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.Surface
import androidx.tv.material3.Text
import coil3.compose.AsyncImage
import dev.livtvee.tv.app.AppViewModel
import dev.livtvee.tv.core.Channel
import dev.livtvee.tv.core.EpgProgram
import dev.livtvee.tv.core.Provider
import dev.livtvee.tv.ui.components.AppButton
import dev.livtvee.tv.ui.components.ChoiceRow
import dev.livtvee.tv.ui.components.EmptyNote
import dev.livtvee.tv.ui.components.LocalPageAutoFocus
import dev.livtvee.tv.ui.components.tryFocus
import dev.livtvee.tv.ui.theme.Tok
import java.text.DateFormat
import java.util.Calendar
import java.util.Date

private const val HALF_HOUR = 30 * 60_000L
private const val WINDOW = 4 * HALF_HOUR // two hours across the screen
private val ChannelColumn = 168.dp
private val RowHeight = 52.dp

private enum class GuideFilter(val label: String) { All("All channels"), Favourites("Favourites"), Samsung("Samsung TV+"), Free("Free IPTV") }

/** Time jumps, as on the desktop guide: hour of the day, or null for "now". */
private enum class Jump(val label: String, val hour: Int?) {
    Now("Now", null), Morning("Morning", 6), Afternoon("Afternoon", 12), Evening("Evening", 18), Night("Night", 21)
}

private val timeFmt: DateFormat = DateFormat.getTimeInstance(DateFormat.SHORT)

private fun floorHalfHour(ms: Long) = ms - Math.floorMod(ms, HALF_HOUR)

private fun startFor(dayOffset: Int, jump: Jump): Long {
    if (jump.hour == null && dayOffset == 0) return floorHalfHour(System.currentTimeMillis())
    return Calendar.getInstance().apply {
        add(Calendar.DAY_OF_YEAR, dayOffset)
        set(Calendar.HOUR_OF_DAY, jump.hour ?: 6)
        set(Calendar.MINUTE, 0)
        set(Calendar.SECOND, 0)
        set(Calendar.MILLISECOND, 0)
    }.timeInMillis
}

@Composable
fun GuidePage(vm: AppViewModel) {
    val sources by vm.sources.collectAsStateWithLifecycle()
    val settings by vm.settings.collectAsStateWithLifecycle()
    val epg by vm.epg.collectAsStateWithLifecycle()
    var filter by rememberSaveable { mutableStateOf(GuideFilter.All) }
    var day by rememberSaveable { mutableIntStateOf(0) }
    // Null once the time was paged with Left/Right: no jump chip is lit.
    var jump by rememberSaveable { mutableStateOf<Jump?>(Jump.Now) }
    var start by rememberSaveable { mutableLongStateOf(startFor(0, Jump.Now)) }
    var details by remember { mutableStateOf<Pair<Channel, EpgProgram>?>(null) }

    val channels = remember(filter, sources, settings.favorites, epg.size) {
        val base = when (filter) {
            GuideFilter.All -> vm.channelsById(settings.favorites) + sources.all
            GuideFilter.Favourites -> vm.channelsById(settings.favorites)
            GuideFilter.Samsung -> sources.all.filter { it.provider == Provider.SamsungTvPlus }
            GuideFilter.Free -> sources.all.filter { it.provider == Provider.Iptv }
        }
        base.distinctBy { it.id }.filter { !epg[it.id].isNullOrEmpty() }
    }
    val end = start + WINDOW
    val firstTile = remember { FocusRequester() }
    var focusedOnce by remember { mutableStateOf(false) }
    val autoFocus = LocalPageAutoFocus.current
    LaunchedEffect(channels.isNotEmpty()) {
        if (channels.isNotEmpty() && !focusedOnce && autoFocus) {
            withFrameNanos { } // let the list lay out its first row
            firstTile.tryFocus()
            focusedOnce = true
        }
    }

    Column(Modifier.fillMaxSize(), verticalArrangement = Arrangement.spacedBy(Tok.SpS)) {
        PageTitle("Guide", DateFormat.getDateInstance(DateFormat.FULL).format(Date(start)))
        Row {
            ChoiceRow(listOf(0, 1), day, { if (it == 0) "Today" else "Tomorrow" }, {
                day = it
                if (it != 0 && (jump == Jump.Now || jump == null)) jump = Jump.Morning
                start = startFor(day, jump ?: Jump.Morning)
            })
            ChoiceRow<Jump?>(Jump.entries.filter { day == 0 || it != Jump.Now }, jump, { it?.label.orEmpty() }, {
                jump = it
                start = startFor(day, it ?: Jump.Now)
            }, Modifier.weight(1f))
        }
        ChoiceRow(GuideFilter.entries.toList(), filter, { it.label }, { filter = it })

        if (channels.isEmpty()) {
            EmptyNote(
                if (sources.loadingSamsung || sources.loadingIptv) "Loading the guide…" else "No guide for these channels yet.",
            )
            return@Column
        }

        BoxWithConstraints(Modifier.fillMaxSize().padding(horizontal = Tok.SafeH)) {
            val lineWidth = maxWidth - ChannelColumn - Tok.SpS
            val perMs = lineWidth.value / WINDOW
            Column {
                TimeRuler(start, lineWidth)
                LazyColumn(
                    contentPadding = PaddingValues(bottom = Tok.SafeV),
                    verticalArrangement = Arrangement.spacedBy(Tok.SpXs),
                ) {
                    items(channels, key = { it.id }) { ch ->
                        val progs = epg[ch.id].orEmpty().filter { it.endMs > start && it.startMs < end }
                        GuideRow(
                            ch = ch,
                            progs = progs,
                            start = start,
                            perMs = perMs,
                            lineWidth = lineWidth,
                            isFirstRow = ch == channels.first(),
                            firstTile = firstTile,
                            hasReminder = { vm.hasReminder(ch.id, it.startMs) },
                            onEdge = { dir ->
                                start += dir * HALF_HOUR
                                jump = null
                            },
                            onOpen = { details = ch to it },
                        )
                    }
                }
            }
            val nowX = (System.currentTimeMillis() - start) * perMs
            if (nowX in 0f..lineWidth.value) {
                // The current time, across every row.
                Box(
                    Modifier
                        .offset(x = ChannelColumn + Tok.SpS + nowX.dp - 1.dp, y = 22.dp)
                        .width(2.dp)
                        .fillMaxHeight()
                        .background(Tok.LiveRed),
                )
            }
        }
    }

    details?.let { (ch, p) ->
        ProgrammeDialog(
            vm, ch, p,
            onDismiss = { details = null },
        )
    }
}

@Composable
private fun TimeRuler(start: Long, lineWidth: Dp) {
    Box(Modifier.fillMaxWidth().height(28.dp)) {
        for (i in 0 until 4) {
            Text(
                timeFmt.format(Date(start + i * HALF_HOUR)),
                style = MaterialTheme.typography.labelMedium,
                color = Tok.Text2,
                modifier = Modifier.offset(x = ChannelColumn + Tok.SpS + lineWidth * (i / 4f)),
            )
        }
    }
}

@Composable
private fun GuideRow(
    ch: Channel,
    progs: List<EpgProgram>,
    start: Long,
    perMs: Float,
    lineWidth: Dp,
    isFirstRow: Boolean,
    firstTile: FocusRequester,
    hasReminder: (EpgProgram) -> Boolean,
    onEdge: (Int) -> Unit,
    onOpen: (EpgProgram) -> Unit,
) {
    val now = System.currentTimeMillis()
    Row(Modifier.height(RowHeight), horizontalArrangement = Arrangement.spacedBy(Tok.SpS)) {
        Row(
            Modifier.width(ChannelColumn).fillMaxHeight().clip(RoundedCornerShape(Tok.RM)).background(Tok.Card).padding(horizontal = Tok.SpS),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Tok.SpS),
        ) {
            Box(Modifier.size(40.dp, 30.dp), contentAlignment = Alignment.Center) {
                if (ch.logoUrl.isNotEmpty()) AsyncImage(ch.logoUrl, null, Modifier.fillMaxSize(), contentScale = ContentScale.Fit)
            }
            Text(ch.name, style = MaterialTheme.typography.bodyMedium, color = Tok.Text, maxLines = 2, overflow = TextOverflow.Ellipsis)
        }
        Box(Modifier.width(lineWidth).fillMaxHeight()) {
            if (progs.isEmpty()) {
                Text(
                    "No listings at this time",
                    style = MaterialTheme.typography.bodyMedium,
                    color = Tok.Dim,
                    modifier = Modifier.align(Alignment.CenterStart).padding(start = Tok.SpM),
                )
            }
            progs.forEachIndexed { i, p ->
                key(p.startMs) {
                    val from = maxOf(p.startMs, start)
                    val to = minOf(p.endMs, start + WINDOW)
                    val x = ((from - start) * perMs).dp
                    val w = (((to - from) * perMs).dp - 3.dp).coerceAtLeast(6.dp)
                    val live = p.isLiveAt(now)
                    Surface(
                        onClick = { onOpen(p) },
                        modifier = Modifier
                            .offset(x = x)
                            .width(w)
                            .fillMaxHeight()
                            .then(if (isFirstRow && i == 0) Modifier.focusRequester(firstTile) else Modifier)
                            .onPreviewKeyEvent { e ->
                                // From the first or last programme in view, Left/Right page the time.
                                if (e.type != KeyEventType.KeyDown) return@onPreviewKeyEvent false
                                when (e.key.nativeKeyCode) {
                                    AndroidKey.KEYCODE_DPAD_LEFT -> if (i == 0) { onEdge(-1); true } else false
                                    AndroidKey.KEYCODE_DPAD_RIGHT -> if (i == progs.lastIndex) { onEdge(1); true } else false
                                    else -> false
                                }
                            },
                        shape = ClickableSurfaceDefaults.shape(RoundedCornerShape(Tok.RM)),
                        scale = ClickableSurfaceDefaults.scale(focusedScale = 1f),
                        colors = ClickableSurfaceDefaults.colors(
                            containerColor = if (live) Tok.SurfaceBright else Tok.Card,
                            contentColor = Tok.Text,
                            focusedContainerColor = Tok.Accent,
                            focusedContentColor = Tok.Ink,
                        ),
                    ) {
                        if (w > 28.dp) {
                            Column(Modifier.padding(horizontal = Tok.SpS, vertical = Tok.SpXs), verticalArrangement = Arrangement.Center) {
                                Text(
                                    (if (hasReminder(p)) "⏰ " else "") + p.title,
                                    style = MaterialTheme.typography.titleSmall,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                                Text(
                                    "${timeFmt.format(Date(p.startMs))} – ${timeFmt.format(Date(p.endMs))}",
                                    style = MaterialTheme.typography.labelSmall,
                                    maxLines = 1,
                                    overflow = TextOverflow.Clip,
                                )
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun ProgrammeDialog(vm: AppViewModel, ch: Channel, p: EpgProgram, onDismiss: () -> Unit) {
    val now = System.currentTimeMillis()
    val live = p.isLiveAt(now)
    val future = p.startMs > now
    val first = remember { FocusRequester() }
    var reminded by remember { mutableStateOf(vm.hasReminder(ch.id, p.startMs)) }
    LaunchedEffect(Unit) { first.tryFocus() }
    Dialog(onDismissRequest = onDismiss) {
        Column(
            Modifier
                .width(520.dp)
                .clip(RoundedCornerShape(Tok.RL))
                .background(Tok.Popover)
                .padding(Tok.SpXl),
            verticalArrangement = Arrangement.spacedBy(Tok.SpM),
        ) {
            Text(p.title, style = MaterialTheme.typography.headlineSmall, color = Tok.Text)
            val day = DateFormat.getDateInstance(DateFormat.MEDIUM).format(Date(p.startMs))
            Text(
                "${ch.name} · $day, ${timeFmt.format(Date(p.startMs))} – ${timeFmt.format(Date(p.endMs))}" + if (live) " · On now" else "",
                style = MaterialTheme.typography.bodyMedium,
                color = Tok.Text2,
            )
            if (p.description.isNotBlank()) {
                Text(p.description, style = MaterialTheme.typography.bodyMedium, color = Tok.Text, maxLines = 6, overflow = TextOverflow.Ellipsis)
            }
            Row(horizontalArrangement = Arrangement.spacedBy(Tok.SpM)) {
                when {
                    future -> AppButton(if (reminded) "Remove reminder" else "Remind me", {
                        vm.toggleReminder(ch, p)
                        reminded = !reminded
                    }, Modifier.focusRequester(first))
                    else -> AppButton(if (live) "Watch now" else "Watch the channel", {
                        onDismiss()
                        vm.play(ch)
                    }, Modifier.focusRequester(first))
                }
                if (future) AppButton("Watch the channel", { onDismiss(); vm.play(ch) })
                AppButton("Close", onDismiss)
            }
        }
    }
}

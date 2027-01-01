package dev.livtvee.tv.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.gestures.BringIntoViewSpec
import androidx.compose.foundation.gestures.LocalBringIntoViewSpec
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.focus.onFocusChanged
import kotlinx.coroutines.launch
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowForward
import androidx.compose.material.icons.filled.DateRange
import androidx.compose.material.icons.filled.Favorite
import androidx.compose.material.icons.filled.FavoriteBorder
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.tv.material3.Button
import androidx.tv.material3.ButtonDefaults
import androidx.tv.material3.ClickableSurfaceDefaults
import androidx.tv.material3.Icon
import androidx.tv.material3.IconButton
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.Surface
import androidx.tv.material3.Text
import dev.livtvee.tv.app.AppViewModel
import dev.livtvee.tv.app.AppViewModel.Page
import dev.livtvee.tv.core.Channel
import dev.livtvee.tv.core.EpgProgram
import dev.livtvee.tv.core.Genres
import dev.livtvee.tv.core.Provider
import dev.livtvee.tv.ui.components.ActivityIndicator
import dev.livtvee.tv.ui.components.AutoFocus
import dev.livtvee.tv.ui.components.CardLift
import dev.livtvee.tv.ui.components.LiftShadow
import dev.livtvee.tv.ui.components.WideChannelCard
import dev.livtvee.tv.ui.components.CardWidth
import dev.livtvee.tv.ui.components.ChannelArt
import dev.livtvee.tv.ui.components.ChannelCard
import dev.livtvee.tv.ui.components.DrmBadge
import dev.livtvee.tv.ui.components.FlagBadge
import dev.livtvee.tv.ui.components.HdBadge
import dev.livtvee.tv.ui.components.LiveBadge
import dev.livtvee.tv.ui.components.ProgressLine
import dev.livtvee.tv.ui.components.ambientBackdrop
import dev.livtvee.tv.ui.components.hudButtonColors
import dev.livtvee.tv.ui.theme.Tok
import java.text.DateFormat
import java.util.Date

private val timeFmt: DateFormat = DateFormat.getTimeInstance(DateFormat.SHORT)
private fun hhmm(ms: Long) = timeFmt.format(Date(ms))

/** Discover: a featured channel filling most of the screen, Up Next, a row per genre, then a row per source. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun HomeScreen(vm: AppViewModel) {
    val sources by vm.sources.collectAsStateWithLifecycle()
    val settings by vm.settings.collectAsStateWithLifecycle()
    val epg by vm.epg.collectAsStateWithLifecycle()
    val current by vm.current.collectAsStateWithLifecycle()

    val recent = remember(sources, settings.recent) { vm.channelsById(settings.recent).take(12) }
    val hero = current ?: recent.firstOrNull() ?: sources.samsung.firstOrNull() ?: sources.iptv.firstOrNull()
    // A row per genre, the favourite genres first, mixing every source (in the chosen languages).
    val genreRows = remember(sources, settings.languages, settings.genres) {
        val shown = Genres.inLanguages(sources.jio + sources.iptv + sources.samsung, settings.languages)
        // JioTV first, then channels from this TV's country, then the rest (each kept in its order).
        val home = vm.homeCountry
        val rank = { ch: Channel -> if (ch.provider == Provider.JioTv) 0 else if (ch.regionOrLang.equals(home, ignoreCase = true)) 1 else 2 }
        val byGenre = shown.sortedBy(rank).groupBy { Genres.of(it.group) }
        Genres.ordered(settings.genres).mapNotNull { g -> byGenre[g]?.takeIf { it.isNotEmpty() }?.let { g to it } }
    }
    val rows = remember(sources, settings.languages) {
        listOfNotNull(
            Triple("JioTV", Page.JioTv, Genres.inLanguages(sources.jio, settings.languages)).takeIf { it.third.isNotEmpty() },
            Triple("Samsung TV+", Page.Samsung, sources.samsung).takeIf { it.third.isNotEmpty() },
            Triple("Free IPTV", Page.Iptv, Genres.inLanguages(sources.iptv, settings.languages)).takeIf { it.third.isNotEmpty() },
        )
    }
    val watch = remember { FocusRequester() }
    AutoFocus(watch, hero != null)
    val nowMs = System.currentTimeMillis()

    if (hero == null) {
        Column(Modifier.fillMaxSize(), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center) {
            ActivityIndicator(size = 44.dp)
            Text(
                if (sources.loadingSamsung || sources.loadingIptv) "Loading channels…" else "No channels loaded. Check the internet connection.",
                style = MaterialTheme.typography.bodyLarge,
                color = Tok.Text2,
                modifier = Modifier.padding(top = Tok.SpL),
            )
        }
        return
    }

    // Rows keep Android TV's pivot scrolling; the page itself scrolls only as far as it must, and
    // the featured area snaps back to the very top whenever it has focus, as on tvOS.
    val pivot = LocalBringIntoViewSpec.current
    val listState = rememberLazyListState()
    val scope = rememberCoroutineScope()
    CompositionLocalProvider(LocalBringIntoViewSpec provides MinimalScroll) {
    LazyColumn(
        state = listState,
        contentPadding = PaddingValues(bottom = Tok.SafeV),
        verticalArrangement = Arrangement.spacedBy(Tok.SpXl),
        modifier = Modifier.fillMaxSize(),
    ) {
        item(key = "hero") {
            val list = epg[hero.id].orEmpty()
            val now = list.firstOrNull { it.isLiveAt(nowMs) }
            val next = now?.let { c -> list.firstOrNull { it.startMs >= c.endMs } }
            Hero(
                ch = hero,
                now = now,
                next = next,
                favorite = hero.id in settings.favorites,
                watchFocus = watch,
                onWatch = { vm.play(hero) },
                onGuide = { vm.open(Page.Guide) },
                onFavorite = { vm.toggleFavorite(hero) },
                modifier = Modifier.onFocusChanged { if (it.hasFocus) scope.launch { listState.animateScrollToItem(0) } },
            )
        }
        if (recent.isNotEmpty()) {
            item(key = "recent") {
                Column(verticalArrangement = Arrangement.spacedBy(Tok.SpS)) {
                    SectionHeader("Up Next")
                    CompositionLocalProvider(LocalBringIntoViewSpec provides pivot) { LazyRow(
                        contentPadding = PaddingValues(horizontal = Tok.SafeH, vertical = Tok.SpM),
                        horizontalArrangement = Arrangement.spacedBy(Tok.SpXl),
                    ) {
                        items(recent, key = { "r" + it.id }) { ch ->
                            WideChannelCard(ch, epg[ch.id]?.firstOrNull { it.isLiveAt(nowMs) }, { vm.play(ch) })
                        }
                    } }
                }
            }
        }
        genreRows.forEach { (genre, list) ->
            item(key = "genre:$genre") {
                Column(verticalArrangement = Arrangement.spacedBy(Tok.SpS)) {
                    SectionHeader(genre, "${list.size} channels")
                    CompositionLocalProvider(LocalBringIntoViewSpec provides pivot) { LazyRow(
                        contentPadding = PaddingValues(horizontal = Tok.SafeH, vertical = Tok.SpM),
                        horizontalArrangement = Arrangement.spacedBy(Tok.SpXl),
                    ) {
                        items(list.take(16), key = { "g$genre" + it.id }) { ch ->
                            ChannelCard(
                                channel = ch,
                                subtitle = epg[ch.id]?.firstOrNull { it.isLiveAt(nowMs) }?.title,
                                onClick = { vm.play(ch) },
                                onLongClick = { vm.toggleFavorite(ch) },
                                favorite = ch.id in settings.favorites,
                                focusKey = "$genre:${ch.id}",
                            )
                        }
                    } }
                }
            }
        }
        rows.forEach { (title, page, list) ->
            item(key = title) {
                Column(verticalArrangement = Arrangement.spacedBy(Tok.SpS)) {
                    SectionHeader(title, "${list.size} channels")
                    CompositionLocalProvider(LocalBringIntoViewSpec provides pivot) { LazyRow(
                        contentPadding = PaddingValues(horizontal = Tok.SafeH, vertical = Tok.SpM),
                        horizontalArrangement = Arrangement.spacedBy(Tok.SpXl),
                    ) {
                        items(list.take(16), key = { title + it.id }) { ch ->
                            ChannelCard(
                                channel = ch,
                                subtitle = epg[ch.id]?.firstOrNull { it.isLiveAt(nowMs) }?.title,
                                onClick = { vm.play(ch) },
                                onLongClick = { vm.toggleFavorite(ch) },
                                favorite = ch.id in settings.favorites,
                                focusKey = "$title:${ch.id}",
                            )
                        }
                        item(key = "$title-all") { SeeAllCard { vm.open(page) } }
                    } }
                }
            }
        }
    }
    }
}

@Composable
private fun SectionHeader(title: String, detail: String? = null) {
    Row(
        Modifier.padding(horizontal = Tok.SafeH),
        verticalAlignment = Alignment.Bottom,
        horizontalArrangement = Arrangement.spacedBy(Tok.SpM),
    ) {
        Text(title, style = MaterialTheme.typography.titleLarge, color = Tok.Text)
        if (detail != null) Text(detail, style = MaterialTheme.typography.bodyMedium, color = Tok.Dim)
    }
}

/** The last tile of a provider row: opens the provider's page. */
@Composable
private fun SeeAllCard(onClick: () -> Unit) {
    Surface(
        onClick = onClick,
        modifier = Modifier.width(CardWidth).aspectRatio(16f / 9f),
        shape = ClickableSurfaceDefaults.shape(RoundedCornerShape(Tok.RL)),
        scale = ClickableSurfaceDefaults.scale(focusedScale = CardLift),
        glow = ClickableSurfaceDefaults.glow(focusedGlow = LiftShadow),
        colors = ClickableSurfaceDefaults.colors(
            containerColor = Tok.Material,
            contentColor = Tok.Text,
            focusedContainerColor = Tok.Accent,
            focusedContentColor = Tok.Ink,
        ),
    ) {
        Column(Modifier.fillMaxSize(), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center) {
            Icon(Icons.AutoMirrored.Filled.ArrowForward, contentDescription = null, modifier = Modifier.size(28.dp))
            Text("See all", style = MaterialTheme.typography.titleSmall, modifier = Modifier.padding(top = Tok.SpS))
        }
    }
}

@Composable
private fun Hero(
    ch: Channel,
    now: EpgProgram?,
    next: EpgProgram?,
    favorite: Boolean,
    watchFocus: FocusRequester,
    onWatch: () -> Unit,
    onGuide: () -> Unit,
    onFavorite: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val nowMs = System.currentTimeMillis()
    // The tvOS top shelf: edge to edge, the channel's colours glowing behind its logo,
    // fading into the page below.
    Box(modifier.fillMaxWidth().height(ShelfHeight).ambientBackdrop(ch.id)) {
        Box(Modifier.fillMaxSize().background(Brush.horizontalGradient(0f to Tok.Bg.copy(alpha = 0.85f), 0.6f to Tok.Bg.copy(alpha = 0.2f), 1f to Color.Transparent)))
        Box(Modifier.fillMaxSize().background(Brush.verticalGradient(0.55f to Color.Transparent, 1f to Tok.Bg)))
        ChannelArt(ch, Modifier.align(Alignment.BottomEnd).padding(end = Tok.SafeH, bottom = Tok.Sp2xl).size(200.dp), corner = Tok.RL)
        Row(Modifier.fillMaxSize().padding(start = Tok.SafeH, end = Tok.SafeH + 200.dp + Tok.Sp2xl, top = Tok.SafeV, bottom = Tok.Sp2xl)) {
            Column(Modifier.weight(1f).fillMaxHeight(), verticalArrangement = Arrangement.Bottom) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Tok.SpS)) {
                    LiveBadge()
                    Text(ch.name, style = MaterialTheme.typography.bodyLarge, color = Tok.Text, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false))
                    ch.channelNo?.takeIf { it > 0 }?.let { Text("#$it", style = MaterialTheme.typography.bodySmall, color = Tok.Dim) }
                    if (ch.provider == Provider.SamsungTvPlus) FlagBadge(ch.regionOrLang)
                    if (ch.isHd) HdBadge()
                    if (ch.isDrm) DrmBadge()
                }
                Text(
                    now?.title ?: ch.name,
                    style = MaterialTheme.typography.displaySmall.copy(fontSize = 30.sp, lineHeight = 34.sp),
                    color = Color.White,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.padding(top = Tok.SpM),
                )
                if (now != null) {
                    Row(Modifier.padding(top = Tok.SpS), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Tok.SpM)) {
                        Text("${hhmm(now.startMs)} – ${hhmm(now.endMs)}", style = MaterialTheme.typography.bodySmall, color = Tok.Text2)
                        ProgressLine(now.progressAt(nowMs), Modifier.width(110.dp))
                        Text("${(now.endMs - nowMs).coerceAtLeast(0) / 60_000} min left", style = MaterialTheme.typography.bodySmall, color = Tok.Muted)
                    }
                } else {
                    Text(ch.group.ifBlank { ch.provider.label }, style = MaterialTheme.typography.bodySmall, color = Tok.Text2, modifier = Modifier.padding(top = Tok.SpS))
                }
                if (next != null) {
                    Text("Up next · ${next.title} at ${hhmm(next.startMs)}", style = MaterialTheme.typography.bodySmall, color = Tok.Dim, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = Tok.SpXs))
                }
                val desc = now?.description?.trim()?.ifEmpty { null } ?: ch.description.trim().ifEmpty { null }
                if (desc != null) {
                    Text(desc, style = MaterialTheme.typography.bodySmall, color = Tok.Text2, maxLines = 2, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = Tok.SpS))
                }
                Box(Modifier.height(Tok.SpL))
                Row(horizontalArrangement = Arrangement.spacedBy(Tok.SpS), verticalAlignment = Alignment.CenterVertically) {
                    Button(
                        onClick = onWatch,
                        modifier = Modifier.focusRequester(watchFocus),
                        scale = ButtonDefaults.scale(focusedScale = 1.06f),
                        colors = ButtonDefaults.colors(
                            containerColor = Tok.Accent,
                            contentColor = Tok.Ink,
                            focusedContainerColor = Color.White,
                            focusedContentColor = Tok.Ink,
                        ),
                    ) {
                        Icon(Icons.Filled.PlayArrow, contentDescription = null, modifier = Modifier.size(18.dp))
                        Text("Watch live", modifier = Modifier.padding(start = Tok.SpS))
                    }
                    Button(onClick = onGuide, colors = hudButtonColors(), scale = ButtonDefaults.scale(focusedScale = 1.06f)) {
                        Icon(Icons.Filled.DateRange, contentDescription = null, modifier = Modifier.size(18.dp))
                        Text("Guide", modifier = Modifier.padding(start = Tok.SpS))
                    }
                    IconButton(
                        onClick = onFavorite,
                        colors = androidx.tv.material3.IconButtonDefaults.colors(
                            containerColor = Tok.Material,
                            contentColor = if (favorite) Tok.LiveRed else Tok.Text,
                            focusedContainerColor = Tok.Accent,
                            focusedContentColor = if (favorite) Tok.LiveRed else Tok.Ink,
                        ),
                    ) {
                        Icon(
                            if (favorite) Icons.Filled.Favorite else Icons.Filled.FavoriteBorder,
                            contentDescription = if (favorite) "Remove favourite" else "Add favourite",
                        )
                    }
                }
            }
        }
    }
}

private val ShelfHeight = 388.dp

/**
 * Scroll only as far as needed to show the focused card, keeping a fifth of the screen free below
 * it for its titles (the TV default pivots every row to the same height instead).
 */
@OptIn(ExperimentalFoundationApi::class)
private val MinimalScroll = object : BringIntoViewSpec {
    override fun calculateScrollDistance(offset: Float, size: Float, containerSize: Float): Float {
        val margin = containerSize * 0.2f
        val end = offset + size
        return when {
            offset < margin && end <= containerSize - margin -> if (offset < 0f) offset - margin else 0f
            end > containerSize - margin -> end - (containerSize - margin)
            else -> 0f
        }
    }
}

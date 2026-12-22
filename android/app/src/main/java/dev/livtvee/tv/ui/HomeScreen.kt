package dev.livtvee.tv.ui

import androidx.compose.foundation.background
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
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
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
import dev.livtvee.tv.core.Provider
import dev.livtvee.tv.ui.components.ActivityIndicator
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
import dev.livtvee.tv.ui.components.tryFocus
import dev.livtvee.tv.ui.theme.Tok
import java.text.DateFormat
import java.util.Date

private val timeFmt: DateFormat = DateFormat.getTimeInstance(DateFormat.SHORT)
private fun hhmm(ms: Long) = timeFmt.format(Date(ms))

/** Discover, as on the desktop: a featured channel, Continue watching, then a row per provider. */
@Composable
fun HomeScreen(vm: AppViewModel) {
    val sources by vm.sources.collectAsStateWithLifecycle()
    val settings by vm.settings.collectAsStateWithLifecycle()
    val epg by vm.epg.collectAsStateWithLifecycle()
    val current by vm.current.collectAsStateWithLifecycle()

    val recent = remember(sources, settings.recent) { vm.channelsById(settings.recent).take(12) }
    val hero = current ?: recent.firstOrNull() ?: sources.samsung.firstOrNull() ?: sources.iptv.firstOrNull()
    val rows = remember(sources) {
        listOfNotNull(
            Triple("Samsung TV+", Page.Samsung, sources.samsung).takeIf { it.third.isNotEmpty() },
            Triple("Free IPTV", Page.Iptv, sources.iptv).takeIf { it.third.isNotEmpty() },
        )
    }
    val watch = remember { FocusRequester() }
    LaunchedEffect(hero != null) { if (hero != null) watch.tryFocus() }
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

    LazyColumn(
        contentPadding = PaddingValues(top = Tok.SafeV, bottom = Tok.SafeV),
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
            )
        }
        if (recent.isNotEmpty()) {
            item(key = "recent") {
                Column(verticalArrangement = Arrangement.spacedBy(Tok.SpS)) {
                    SectionHeader("Continue watching")
                    LazyRow(
                        contentPadding = PaddingValues(horizontal = Tok.SafeH, vertical = Tok.SpS),
                        horizontalArrangement = Arrangement.spacedBy(Tok.SpM),
                    ) {
                        items(recent, key = { "r" + it.id }) { ch ->
                            dev.livtvee.tv.ui.components.WideChannelCard(ch, epg[ch.id]?.firstOrNull { it.isLiveAt(nowMs) }, { vm.play(ch) })
                        }
                    }
                }
            }
        }
        rows.forEach { (title, page, list) ->
            item(key = title) {
                Column(verticalArrangement = Arrangement.spacedBy(Tok.SpS)) {
                    SectionHeader(title, "${list.size} channels")
                    LazyRow(
                        contentPadding = PaddingValues(horizontal = Tok.SafeH, vertical = Tok.SpS),
                        horizontalArrangement = Arrangement.spacedBy(Tok.SpL),
                    ) {
                        items(list.take(16), key = { title + it.id }) { ch ->
                            ChannelCard(
                                channel = ch,
                                subtitle = epg[ch.id]?.firstOrNull { it.isLiveAt(nowMs) }?.title,
                                onClick = { vm.play(ch) },
                                onLongClick = { vm.toggleFavorite(ch) },
                                favorite = ch.id in settings.favorites,
                            )
                        }
                        item(key = "$title-all") { SeeAllCard { vm.open(page) } }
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
        modifier = Modifier.width(CardWidth).aspectRatio(1f),
        shape = ClickableSurfaceDefaults.shape(RoundedCornerShape(Tok.RL)),
        scale = ClickableSurfaceDefaults.scale(focusedScale = 1.08f),
        colors = ClickableSurfaceDefaults.colors(
            containerColor = Tok.Card,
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
) {
    val nowMs = System.currentTimeMillis()
    Box(
        Modifier
            .padding(horizontal = Tok.SafeH)
            .fillMaxWidth()
            .height(236.dp)
            .clip(RoundedCornerShape(Tok.RL + 4.dp))
            .ambientBackdrop(ch.id),
    ) {
        // A soft dark wash on the text side keeps the copy readable on any glow.
        Box(Modifier.fillMaxSize().background(Brush.horizontalGradient(listOf(Color(0x99080A0F), Color.Transparent))))
        Row(Modifier.fillMaxSize().padding(horizontal = Tok.Sp2xl, vertical = Tok.SpXl), horizontalArrangement = Arrangement.spacedBy(Tok.Sp2xl)) {
            Column(Modifier.weight(1f).fillMaxHeight()) {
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
                Box(Modifier.weight(1f))
                Row(horizontalArrangement = Arrangement.spacedBy(Tok.SpS), verticalAlignment = Alignment.CenterVertically) {
                    Button(
                        onClick = onWatch,
                        modifier = Modifier.focusRequester(watchFocus),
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
                    Button(onClick = onGuide, colors = hudButtonColors()) {
                        Icon(Icons.Filled.DateRange, contentDescription = null, modifier = Modifier.size(18.dp))
                        Text("Guide", modifier = Modifier.padding(start = Tok.SpS))
                    }
                    IconButton(
                        onClick = onFavorite,
                        colors = androidx.tv.material3.IconButtonDefaults.colors(
                            containerColor = Tok.Surface,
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
            ChannelArt(ch, Modifier.fillMaxHeight().aspectRatio(1f))
        }
    }
}

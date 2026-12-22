package dev.livtvee.tv.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.Text
import dev.livtvee.tv.app.AppViewModel
import dev.livtvee.tv.core.Channel
import dev.livtvee.tv.ui.components.ActivityIndicator
import dev.livtvee.tv.ui.components.ChannelCard
import dev.livtvee.tv.ui.components.tryFocus
import dev.livtvee.tv.ui.theme.Tok
import java.util.Locale

private data class HomeRow(val title: String, val channels: List<Channel>)

@Composable
fun HomeScreen(vm: AppViewModel) {
    val sources by vm.sources.collectAsStateWithLifecycle()
    val settings by vm.settings.collectAsStateWithLifecycle()
    val epg by vm.epg.collectAsStateWithLifecycle()

    val rows = remember(sources, settings.favorites, settings.recent) {
        buildList {
            vm.channelsById(settings.recent).takeIf { it.isNotEmpty() }?.let { add(HomeRow("Continue watching", it)) }
            vm.channelsById(settings.favorites).takeIf { it.isNotEmpty() }?.let { add(HomeRow("Favourites", it)) }
            val local = sources.samsung.filter { it.regionOrLang == vm.homeCountry }
            val country = runCatching { Locale.Builder().setRegion(vm.homeCountry).build().displayCountry }.getOrNull()
                ?.ifBlank { null } ?: vm.homeCountry
            if (local.isNotEmpty()) add(HomeRow("Samsung TV Plus · $country", local.take(80)))
            sources.samsung.filter { it.regionOrLang != vm.homeCountry }.takeIf { it.isNotEmpty() }
                ?.let { add(HomeRow("Samsung TV Plus · World", it.take(80))) }
            // Free channels by category, biggest first.
            sources.iptv.groupBy { it.group }.entries.sortedByDescending { it.value.size }.take(6).forEach { (g, chs) ->
                add(HomeRow("Free · $g", chs.take(60)))
            }
        }
    }
    val firstCard = remember { FocusRequester() }
    val hasRows = rows.isNotEmpty()
    LaunchedEffect(hasRows) { if (hasRows) firstCard.tryFocus() }

    Box(
        Modifier
            .fillMaxSize()
            .background(Brush.radialGradient(listOf(Color(0xFF1E2433), Tok.Bg), radius = 1800f)),
    ) {
        LazyColumn(
            contentPadding = PaddingValues(vertical = Tok.SafeV),
            verticalArrangement = Arrangement.spacedBy(Tok.SpL),
            modifier = Modifier.fillMaxSize(),
        ) {
            item {
                Row(
                    Modifier.fillMaxWidth().padding(horizontal = Tok.SafeH),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text("livTvee", style = MaterialTheme.typography.displaySmall, color = Tok.Text)
                    if (sources.loadingSamsung || sources.loadingIptv) {
                        Row(
                            Modifier.padding(start = Tok.SpXl),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(Tok.SpM),
                        ) {
                            ActivityIndicator(size = Tok.SpXl)
                            Text(if (sources.loadingSamsung) "Loading channels" else "Loading free channels", style = MaterialTheme.typography.bodyLarge, color = Tok.Text2)
                        }
                    }
                }
            }
            rows.forEachIndexed { rowIndex, row ->
                item(key = row.title) {
                    Column(verticalArrangement = Arrangement.spacedBy(Tok.SpXs)) {
                        Text(
                            row.title,
                            style = MaterialTheme.typography.titleLarge,
                            color = Tok.Text,
                            modifier = Modifier.padding(horizontal = Tok.SafeH),
                        )
                        LazyRow(
                            contentPadding = PaddingValues(horizontal = Tok.SafeH, vertical = Tok.SpM),
                            horizontalArrangement = Arrangement.spacedBy(Tok.SpL),
                        ) {
                            items(row.channels, key = { row.title + it.id }) { ch ->
                                val now = epg[ch.id]?.firstOrNull { it.isLiveAt(System.currentTimeMillis()) }
                                ChannelCard(
                                    channel = ch,
                                    subtitle = now?.title,
                                    onClick = { vm.play(ch) },
                                    onLongClick = { vm.toggleFavorite(ch) },
                                    modifier = if (rowIndex == 0 && ch == row.channels.first()) {
                                        Modifier.focusRequester(firstCard)
                                    } else {
                                        Modifier
                                    },
                                )
                            }
                        }
                    }
                }
            }
            if (!hasRows && !sources.loadingSamsung && !sources.loadingIptv) {
                item {
                    Text(
                        "No channels loaded. Check the internet connection.",
                        style = MaterialTheme.typography.bodyLarge,
                        color = Tok.Text2,
                        modifier = Modifier.padding(horizontal = Tok.SafeH),
                    )
                }
            }
        }
    }
}

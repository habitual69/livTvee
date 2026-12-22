package dev.livtvee.tv.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.Text
import dev.livtvee.tv.app.AppViewModel
import dev.livtvee.tv.app.AppViewModel.Page
import dev.livtvee.tv.core.Channel
import dev.livtvee.tv.ui.components.ActivityIndicator
import dev.livtvee.tv.ui.components.CardWidth
import dev.livtvee.tv.ui.components.ChannelCard
import dev.livtvee.tv.ui.components.ChoiceRow
import dev.livtvee.tv.ui.components.EmptyNote
import dev.livtvee.tv.ui.components.tryFocus
import dev.livtvee.tv.ui.theme.Tok

private const val ALL = "All"

/** Page title with an optional count and spinner, shared by every page. */
@Composable
fun PageTitle(title: String, detail: String? = null, loading: Boolean = false) {
    Row(
        Modifier.fillMaxWidth().padding(start = Tok.SafeH, end = Tok.SafeH, top = Tok.SafeV),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Tok.SpL),
    ) {
        Text(title, style = MaterialTheme.typography.displaySmall, color = Tok.Text)
        if (detail != null) Text(detail, style = MaterialTheme.typography.bodyLarge, color = Tok.Text2)
        if (loading) ActivityIndicator(size = Tok.SpXl)
    }
}

/** A provider page: filters on top, every matching channel in a grid. */
@Composable
fun ChannelsPage(vm: AppViewModel, page: Page) {
    val sources by vm.sources.collectAsStateWithLifecycle()
    val settings by vm.settings.collectAsStateWithLifecycle()
    val epg by vm.epg.collectAsStateWithLifecycle()
    var region by rememberSaveable(page) { mutableStateOf(ALL) }
    var category by rememberSaveable(page) { mutableStateOf(ALL) }

    val all = remember(page, sources, settings.favorites) { vm.channelsFor(page) }
    val regions = remember(all) {
        listOf(ALL) + all.map { it.regionOrLang }.filter { it.isNotBlank() }.distinct().sortedBy { vm.regionName(it) }
    }
    val inRegion = remember(all, region) { if (region == ALL) all else all.filter { it.regionOrLang == region } }
    val categories = remember(inRegion) {
        listOf(ALL) + inRegion.groupingBy { it.group }.eachCount().filterKeys { it.isNotBlank() }
            .entries.sortedByDescending { it.value }.map { it.key }
    }
    if (category !in categories) category = ALL
    val shown = remember(inRegion, category) { if (category == ALL) inRegion else inRegion.filter { it.group == category } }
    val loading = when (page) {
        Page.Samsung -> sources.loadingSamsung
        Page.Iptv -> sources.loadingIptv
        else -> sources.loadingSamsung || sources.loadingIptv
    }

    Column(Modifier.fillMaxSize(), verticalArrangement = Arrangement.spacedBy(Tok.SpS)) {
        PageTitle(page.label, if (all.isEmpty()) null else "${shown.size} channels", loading)
        if (regions.size > 2) ChoiceRow(regions, region, { if (it == ALL) "All regions" else vm.regionName(it) }, { region = it })
        if (categories.size > 2) ChoiceRow(categories, category, { if (it == ALL) "All categories" else it }, { category = it })
        when {
            shown.isNotEmpty() -> ChannelGrid(vm, shown, epg, focusFirst = true)
            loading -> Unit
            page == Page.Favourites -> EmptyNote("No favourites yet. Hold OK on a channel, or use the button in the player, to add one.")
            page == Page.Iptv && !settings.iptvEnabled -> EmptyNote("Free IPTV is off. Turn it on in Settings.")
            else -> EmptyNote("No channels here. Check the internet connection, then refresh in Settings.")
        }
    }
}

@Composable
fun ChannelGrid(
    vm: AppViewModel,
    channels: List<Channel>,
    epg: Map<String, List<dev.livtvee.tv.core.EpgProgram>>,
    focusFirst: Boolean = false,
) {
    val now = System.currentTimeMillis()
    val first = remember { FocusRequester() }
    LaunchedEffect(Unit) { if (focusFirst) first.tryFocus() }
    LazyVerticalGrid(
        columns = GridCells.Adaptive(CardWidth),
        contentPadding = PaddingValues(horizontal = Tok.SafeH, vertical = Tok.SpL),
        horizontalArrangement = Arrangement.spacedBy(Tok.SpL),
        verticalArrangement = Arrangement.spacedBy(Tok.SpXl),
        modifier = Modifier.fillMaxSize(),
    ) {
        items(channels, key = { it.id }) { ch ->
            ChannelCard(
                channel = ch,
                subtitle = epg[ch.id]?.firstOrNull { it.isLiveAt(now) }?.title,
                onClick = { vm.play(ch) },
                onLongClick = { vm.toggleFavorite(ch) },
                modifier = Modifier.fillMaxWidth().then(if (ch == channels.first()) Modifier.focusRequester(first) else Modifier),
            )
        }
    }
}

package dev.livtvee.tv.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ArrowDropDown
import androidx.compose.material.icons.filled.Place
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.tv.material3.ClickableSurfaceDefaults
import androidx.tv.material3.Icon
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.Surface
import androidx.tv.material3.Text
import dev.livtvee.tv.app.AppViewModel
import dev.livtvee.tv.app.AppViewModel.Page
import dev.livtvee.tv.core.Channel
import dev.livtvee.tv.core.EpgProgram
import dev.livtvee.tv.ui.components.ActivityIndicator
import dev.livtvee.tv.ui.components.CardWidth
import dev.livtvee.tv.ui.components.ChannelCard
import dev.livtvee.tv.ui.components.AutoFocus
import dev.livtvee.tv.ui.components.EmptyNote
import dev.livtvee.tv.ui.components.LocalTopInset
import dev.livtvee.tv.ui.components.flagEmoji
import dev.livtvee.tv.ui.components.tryFocus
import dev.livtvee.tv.ui.theme.Tok

private const val ALL = "All"

/** Page title with an optional count, a spinner and something on the right. */
@Composable
fun PageTitle(title: String, detail: String? = null, loading: Boolean = false, trailing: @Composable () -> Unit = {}) {
    Row(
        Modifier.fillMaxWidth().padding(start = Tok.SafeH, end = Tok.SafeH, top = LocalTopInset.current),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Tok.SpL),
    ) {
        Text(title, style = MaterialTheme.typography.displaySmall, color = Tok.Text)
        if (detail != null) Text(detail, style = MaterialTheme.typography.bodyLarge, color = Tok.Text2)
        if (loading) ActivityIndicator(size = Tok.SpXl)
        Box(Modifier.weight(1f))
        trailing()
    }
}

/**
 * A provider page built for the remote: categories in a list down the left (with counts), the
 * channels beside it, and a region button that opens a full-height list with flags.
 */
@Composable
fun ChannelsPage(vm: AppViewModel, page: Page) {
    val sources by vm.sources.collectAsStateWithLifecycle()
    val settings by vm.settings.collectAsStateWithLifecycle()
    val epg by vm.epg.collectAsStateWithLifecycle()
    var region by rememberSaveable(page) { mutableStateOf(ALL) }
    var category by rememberSaveable(page) { mutableStateOf(ALL) }
    var picking by remember { mutableStateOf(false) }

    val all = remember(page, sources, settings.favorites) { vm.channelsFor(page) }
    val regions = remember(all) {
        all.groupingBy { it.regionOrLang.trim() }.eachCount().filterKeys { it.isNotEmpty() }
            .entries.sortedByDescending { it.value }.map { it.key to it.value }
    }
    if (region != ALL && regions.none { it.first == region }) region = ALL
    val inRegion = remember(all, region) { if (region == ALL) all else all.filter { it.regionOrLang.trim() == region } }
    val categories = remember(inRegion) {
        inRegion.groupingBy { it.group.trim().ifEmpty { "Other" } }.eachCount()
            .entries.sortedByDescending { it.value }.map { it.key to it.value }
    }
    if (category != ALL && categories.none { it.first == category }) category = ALL
    val shown = remember(inRegion, category) {
        if (category == ALL) inRegion else inRegion.filter { it.group.trim().ifEmpty { "Other" } == category }
    }
    val loading = when (page) {
        Page.Samsung -> sources.loadingSamsung
        Page.Iptv -> sources.loadingIptv
        else -> sources.loadingSamsung || sources.loadingIptv
    }
    val regionWord = when (page) {
        Page.Iptv -> "country"
        Page.JioTv -> "language"
        else -> "region"
    }
    val allWord = when (page) {
        Page.Iptv -> "All countries"
        Page.JioTv -> "All languages"
        else -> "All regions"
    }

    Column(Modifier.fillMaxSize(), verticalArrangement = Arrangement.spacedBy(Tok.SpM)) {
        PageTitle(page.label, if (all.isEmpty()) null else "${shown.size} of ${all.size}", loading) {
            if (regions.size > 1) {
                RegionButton(
                    label = if (region == ALL) allWord else vm.regionName(region),
                    flag = if (region == ALL) null else flagEmoji(region),
                    onClick = { picking = true },
                )
            }
        }
        when {
            all.isEmpty() && loading -> Unit
            all.isEmpty() -> EmptyNote(
                when {
                    page == Page.Favourites -> "No favourites yet. Hold OK on a channel, or use the button in the player, to add one."
                    page == Page.Iptv && !settings.iptvEnabled -> "Free IPTV is off. Turn it on in Settings."
                    else -> "No channels here. Check the internet connection, then reload in Settings."
                },
            )
            else -> Row(Modifier.fillMaxSize().padding(start = Tok.SafeH)) {
                if (categories.size > 1) {
                    CategoryRail(
                        items = listOf(ALL to inRegion.size) + categories,
                        selected = category,
                        onSelect = { category = it },
                    )
                }
                ChannelGrid(vm, shown, epg, settings.favorites, focusFirst = true, modifier = Modifier.weight(1f))
            }
        }
    }

    if (picking) {
        RegionPicker(
            title = "Choose a $regionWord",
            items = listOf(ALL to all.size) + regions,
            selected = region,
            name = { if (it == ALL) allWord else vm.regionName(it) },
            onPick = {
                region = it
                category = ALL
                picking = false
            },
            onDismiss = { picking = false },
        )
    }
}

@Composable
private fun RegionButton(label: String, flag: String?, onClick: () -> Unit) {
    Surface(
        onClick = onClick,
        shape = ClickableSurfaceDefaults.shape(RoundedCornerShape(Tok.RM)),
        scale = ClickableSurfaceDefaults.scale(focusedScale = 1.04f),
        colors = ClickableSurfaceDefaults.colors(
            containerColor = Tok.Surface,
            contentColor = Tok.Text,
            focusedContainerColor = Tok.Accent,
            focusedContentColor = Tok.Ink,
        ),
    ) {
        Row(Modifier.padding(horizontal = Tok.SpL, vertical = Tok.SpS), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Tok.SpS)) {
            if (flag != null) Text(flag, fontSize = 18.sp) else Icon(Icons.Filled.Place, contentDescription = null, modifier = Modifier.size(18.dp))
            Text(label, style = MaterialTheme.typography.titleSmall)
            Icon(Icons.Filled.ArrowDropDown, contentDescription = null, modifier = Modifier.size(20.dp))
        }
    }
}

/** One row of a vertical list: a label, an optional flag and a count; the chosen one is filled. */
@Composable
private fun ListRow(label: String, count: Int, selected: Boolean, onClick: () -> Unit, modifier: Modifier = Modifier, flag: String? = null) {
    Surface(
        onClick = onClick,
        modifier = modifier.fillMaxWidth().height(40.dp),
        shape = ClickableSurfaceDefaults.shape(RoundedCornerShape(Tok.RM)),
        scale = ClickableSurfaceDefaults.scale(focusedScale = 1f),
        colors = ClickableSurfaceDefaults.colors(
            containerColor = if (selected) Tok.SurfaceBright else androidx.compose.ui.graphics.Color.Transparent,
            contentColor = if (selected) Tok.Text else Tok.Text2,
            focusedContainerColor = Tok.Accent,
            focusedContentColor = Tok.Ink,
        ),
    ) {
        Row(Modifier.fillMaxSize().padding(horizontal = Tok.SpM), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Tok.SpS)) {
            if (flag != null) Text(flag, fontSize = 16.sp)
            Text(label, style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
            Text("$count", style = MaterialTheme.typography.labelMedium)
        }
    }
}

@Composable
private fun CategoryRail(items: List<Pair<String, Int>>, selected: String, onSelect: (String) -> Unit) {
    val chosen = remember { FocusRequester() }
    LazyColumn(
        modifier = Modifier
            .width(196.dp)
            .fillMaxHeight()
            // Coming in from the grid lands on the chosen category, not the nearest one.
            .focusProperties { onEnter = { chosen.tryFocus() } },
        contentPadding = PaddingValues(top = Tok.SpXs, bottom = Tok.SafeV, end = Tok.SpM),
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        items(items, key = { it.first }) { (name, count) ->
            ListRow(
                label = if (name == ALL) "All categories" else name,
                count = count,
                selected = name == selected,
                onClick = { onSelect(name) },
                modifier = if (name == selected) Modifier.focusRequester(chosen) else Modifier,
            )
        }
    }
}

/** A full-height list on the right, like a TV settings panel; opens on the current choice. */
@Composable
private fun RegionPicker(
    title: String,
    items: List<Pair<String, Int>>,
    selected: String,
    name: (String) -> String,
    onPick: (String) -> Unit,
    onDismiss: () -> Unit,
) {
    val chosen = remember { FocusRequester() }
    val start = items.indexOfFirst { it.first == selected }.coerceAtLeast(0)
    val state = rememberLazyListState(initialFirstVisibleItemIndex = (start - 3).coerceAtLeast(0))
    LaunchedEffect(Unit) {
        androidx.compose.runtime.withFrameNanos { }
        chosen.tryFocus()
    }
    Dialog(onDismissRequest = onDismiss, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.CenterEnd) {
            Column(
                Modifier
                    .width(340.dp)
                    .fillMaxHeight()
                    .clip(RoundedCornerShape(topStart = Tok.RL, bottomStart = Tok.RL))
                    .background(Tok.Popover)
                    .padding(horizontal = Tok.SpL, vertical = Tok.SafeV),
                verticalArrangement = Arrangement.spacedBy(Tok.SpM),
            ) {
                Text(title, style = MaterialTheme.typography.headlineSmall, color = Tok.Text, modifier = Modifier.padding(start = Tok.SpM))
                LazyColumn(state = state, verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    items(items, key = { it.first }) { (code, count) ->
                        ListRow(
                            label = name(code),
                            count = count,
                            selected = code == selected,
                            onClick = { onPick(code) },
                            flag = if (code == ALL) "🌐" else flagEmoji(code),
                            modifier = if (code == selected) Modifier.focusRequester(chosen) else Modifier,
                        )
                    }
                }
            }
        }
    }
}

@Composable
fun ChannelGrid(
    vm: AppViewModel,
    channels: List<Channel>,
    epg: Map<String, List<EpgProgram>>,
    favorites: List<String>,
    modifier: Modifier = Modifier,
    focusFirst: Boolean = false,
    startPadding: androidx.compose.ui.unit.Dp = Tok.SpM,
) {
    val now = System.currentTimeMillis()
    val first = remember { FocusRequester() }
    if (focusFirst) AutoFocus(first)
    LazyVerticalGrid(
        columns = GridCells.Adaptive(CardWidth),
        contentPadding = PaddingValues(start = startPadding, end = Tok.SafeH, top = Tok.SpS, bottom = Tok.SafeV),
        horizontalArrangement = Arrangement.spacedBy(Tok.SpL),
        verticalArrangement = Arrangement.spacedBy(Tok.SpL),
        modifier = modifier.fillMaxSize(),
    ) {
        items(channels, key = { it.id }) { ch ->
            ChannelCard(
                channel = ch,
                subtitle = epg[ch.id]?.firstOrNull { it.isLiveAt(now) }?.title,
                onClick = { vm.play(ch) },
                onLongClick = { vm.toggleFavorite(ch) },
                favorite = ch.id in favorites,
                width = CardWidth,
                modifier = Modifier.fillMaxWidth().then(if (ch == channels.first()) Modifier.focusRequester(first) else Modifier),
            )
        }
    }
}

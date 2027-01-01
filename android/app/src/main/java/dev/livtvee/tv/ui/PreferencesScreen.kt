package dev.livtvee.tv.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Check
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.tv.material3.Button
import androidx.tv.material3.ButtonDefaults
import androidx.tv.material3.ClickableSurfaceDefaults
import androidx.tv.material3.Icon
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.Surface
import androidx.tv.material3.Text
import dev.livtvee.tv.app.ALL_REGIONS
import dev.livtvee.tv.app.AppViewModel
import dev.livtvee.tv.core.Genres
import dev.livtvee.tv.providers.jiotv.JioConst
import dev.livtvee.tv.ui.components.AutoFocus
import dev.livtvee.tv.ui.components.flagEmoji
import dev.livtvee.tv.ui.components.hudButtonColors
import dev.livtvee.tv.ui.theme.Tok

/** The languages offered, in JioTV's order (its ids 1–16). */
private val LANGUAGES: List<String> = (1..16).map(JioConst::languageName)

/**
 * The first-run questions, also opened from Settings: which languages to list, then which genres
 * Home shows first. Both can be skipped; nothing is filtered until something is picked.
 */
@Composable
fun PreferencesScreen(vm: AppViewModel) {
    val settings by vm.settings.collectAsStateWithLifecycle()
    val sources by vm.sources.collectAsStateWithLifecycle()
    var step by rememberSaveable { mutableStateOf(0) }
    val languages = remember { mutableStateListOf<String>().apply { addAll(settings.languages) } }
    val genres = remember { mutableStateListOf<String>().apply { addAll(settings.genres) } }
    // Samsung TV+ regions as upper-case codes. First time: this TV's country, when Samsung has it.
    val regions = remember {
        mutableStateListOf<String>().apply {
            val saved = settings.samsungRegions.map { it.uppercase() }.filter { it != ALL_REGIONS.uppercase() }
            if (saved.isNotEmpty()) addAll(saved)
            else if (!settings.prefsDone && sources.samsungRegions.any { it.first.equals(vm.homeCountry, true) }) add(vm.homeCountry)
        }
    }
    val regionOptions = remember(sources.samsungRegions) { sources.samsungRegions.map { it.first.uppercase() } }
    val regionCounts = remember(sources.samsungRegions) { vm.samsungRegionCounts() }
    // Channel counts beside each choice, from whatever has loaded so far.
    val langCounts = remember(sources) {
        val counts = HashMap<String, Int>()
        sources.jio.forEach { counts.merge(it.regionOrLang, 1, Int::plus) }
        sources.iptv.forEach { ch -> ch.languages.forEach { counts.merge(it, 1, Int::plus) } }
        counts
    }
    val genreCounts = remember(sources) {
        sources.all.mapNotNull { Genres.of(it.group) }.groupingBy { it }.eachCount()
    }

    // The region step only when Samsung TV+ has loaded its regions.
    val steps = if (regionOptions.isEmpty()) 2 else 3
    BackHandler(enabled = step > 0) { step-- }
    val finish = { vm.savePreferences(languages.toList(), genres.toList(), regions.toList()) }

    Box(
        Modifier
            .fillMaxSize()
            .background(Brush.radialGradient(listOf(Color(0xFF1E2433), Tok.Bg), radius = 1800f)),
    ) {
        if (step == 0) {
            Question(
                stepLabel = "Step 1 of $steps",
                title = "What do you watch?",
                lead = "Pick the languages you watch. JioTV and free channels are listed only in these languages. " +
                    "You can change this any time in Settings.",
                options = LANGUAGES,
                counts = langCounts,
                picked = languages,
                ordered = false,
                skipLabel = "All languages",
                onSkip = {
                    languages.clear()
                    step = 1
                },
                onContinue = { step = 1 },
            )
        } else if (step == 1 && steps == 3) {
            Question(
                stepLabel = "Step 2 of 3",
                title = "Where is your Samsung TV+?",
                lead = "Pick the Samsung TV+ regions to list. Their channels are the only ones shown, and most play only " +
                    "inside their own region. You can change this any time in Settings.",
                options = regionOptions,
                counts = regionCounts,
                picked = regions,
                ordered = false,
                skipLabel = "All regions",
                onSkip = {
                    regions.clear()
                    step = 2
                },
                onContinue = { step = 2 },
                label = { code -> listOfNotNull(flagEmoji(code), vm.regionName(code)).joinToString(" ") },
            )
        } else {
            Question(
                stepLabel = "Step $steps of $steps",
                title = "What do you like?",
                lead = "Pick your favourite kinds of channel, most important first. Home shows their rows in that order. " +
                    "You can change this any time in Settings.",
                options = Genres.all,
                counts = genreCounts,
                picked = genres,
                ordered = true,
                skipLabel = "No preference",
                onSkip = {
                    genres.clear()
                    finish()
                },
                onContinue = finish,
            )
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Question(
    stepLabel: String,
    title: String,
    lead: String,
    options: List<String>,
    counts: Map<String, Int>,
    picked: MutableList<String>,
    ordered: Boolean,
    skipLabel: String,
    onSkip: () -> Unit,
    onContinue: () -> Unit,
    label: (String) -> String = { it },
) {
    val first = remember(title) { FocusRequester() }
    AutoFocus(first)
    Column(
        Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = Tok.SafeH * 2, vertical = Tok.SafeV + Tok.SpXl),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(stepLabel, style = MaterialTheme.typography.labelLarge, color = Tok.Dim)
        Text(title, style = MaterialTheme.typography.displaySmall, color = Tok.Text, modifier = Modifier.padding(top = Tok.SpS))
        Text(
            lead,
            style = MaterialTheme.typography.bodyLarge,
            color = Tok.Text2,
            textAlign = TextAlign.Center,
            modifier = Modifier.widthIn(max = 620.dp).padding(top = Tok.SpM),
        )
        FlowRow(
            Modifier.fillMaxWidth().padding(top = Tok.Sp2xl),
            horizontalArrangement = Arrangement.spacedBy(Tok.SpM, Alignment.CenterHorizontally),
            verticalArrangement = Arrangement.spacedBy(Tok.SpM),
        ) {
            options.forEachIndexed { i, option ->
                val rank = picked.indexOf(option)
                OptionPill(
                    label = label(option),
                    count = counts[option],
                    rank = if (ordered && rank >= 0) rank + 1 else null,
                    selected = rank >= 0,
                    onClick = { if (rank >= 0) picked.remove(option) else picked.add(option) },
                    modifier = if (i == 0) Modifier.focusRequester(first) else Modifier,
                )
            }
        }
        Row(Modifier.padding(top = Tok.Sp2xl), horizontalArrangement = Arrangement.spacedBy(Tok.SpM)) {
            Button(
                onClick = onContinue,
                enabled = picked.isNotEmpty(),
                scale = ButtonDefaults.scale(focusedScale = 1.06f),
                colors = ButtonDefaults.colors(
                    containerColor = Tok.Accent,
                    contentColor = Tok.Ink,
                    focusedContainerColor = Color.White,
                    focusedContentColor = Tok.Ink,
                    disabledContainerColor = Tok.Material,
                    disabledContentColor = Tok.Dim,
                ),
            ) {
                Text(if (picked.isEmpty()) "Pick at least one" else "Continue · ${picked.size} selected")
            }
            Button(onClick = onSkip, colors = hudButtonColors(), scale = ButtonDefaults.scale(focusedScale = 1.06f)) {
                Text(skipLabel)
            }
        }
    }
}

/** One choice: filled when picked, with its place in the order when the order matters. */
@Composable
private fun OptionPill(
    label: String,
    count: Int?,
    rank: Int?,
    selected: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Surface(
        onClick = onClick,
        modifier = modifier,
        shape = ClickableSurfaceDefaults.shape(RoundedCornerShape(50)),
        scale = ClickableSurfaceDefaults.scale(focusedScale = 1.08f),
        colors = ClickableSurfaceDefaults.colors(
            containerColor = if (selected) Tok.SurfaceBright else Tok.Material,
            contentColor = if (selected) Tok.Text else Tok.Text2,
            focusedContainerColor = Tok.Accent,
            focusedContentColor = Tok.Ink,
        ),
    ) {
        Row(
            Modifier.padding(horizontal = Tok.SpXl, vertical = Tok.SpM),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Tok.SpS),
        ) {
            when {
                rank != null -> Box(
                    Modifier.size(22.dp).clip(CircleShape).background(Tok.Green),
                    contentAlignment = Alignment.Center,
                ) { Text("$rank", style = MaterialTheme.typography.labelMedium, color = Tok.Ink) }
                selected -> Icon(Icons.Filled.Check, contentDescription = null, tint = Tok.Green, modifier = Modifier.size(18.dp))
            }
            Text(label, style = MaterialTheme.typography.titleSmall)
            if (count != null && count > 0) Text("$count", style = MaterialTheme.typography.bodySmall, color = Tok.Dim)
        }
    }
}

package dev.livtvee.tv.ui

import android.content.ActivityNotFoundException
import android.content.Intent
import android.speech.RecognizerIntent
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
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
import dev.livtvee.tv.app.AppViewModel
import dev.livtvee.tv.ui.components.AppButton
import dev.livtvee.tv.ui.components.AutoFocus
import dev.livtvee.tv.ui.components.EmptyNote
import dev.livtvee.tv.ui.components.TextInput
import dev.livtvee.tv.ui.components.tryFocus
import dev.livtvee.tv.ui.theme.Tok
import java.util.Locale
import dev.livtvee.tv.core.Provider
import dev.livtvee.tv.core.Channel

/** Search by channel name or by what's on now; type with the TV keyboard or speak. */
@Composable
fun SearchPage(vm: AppViewModel) {
    val sources by vm.sources.collectAsStateWithLifecycle()
    val epg by vm.epg.collectAsStateWithLifecycle()
    val settings by vm.settings.collectAsStateWithLifecycle()
    var query by rememberSaveable { mutableStateOf("") }
    val field = remember { FocusRequester() }
    AutoFocus(field)

    val voice = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { r ->
        r.data?.getStringArrayListExtra(RecognizerIntent.EXTRA_RESULTS)?.firstOrNull()?.let { query = it }
    }

    val q = query.trim().lowercase(Locale.ROOT)
    val results = remember(q, sources, epg) {
        if (q.length < 2) {
            emptyList()
        } else {
            val now = System.currentTimeMillis()
            val byName = sources.all.filter { it.name.lowercase(Locale.ROOT).contains(q) }
            val byShow = sources.all.filter { ch ->
                epg[ch.id]?.firstOrNull { it.isLiveAt(now) }?.title?.lowercase(Locale.ROOT)?.contains(q) == true
            }
            // Names that start with the query first, then channels that play here: Samsung TV+
            // channels from other countries are refused outside them, so they go last.
            val home = vm.homeCountry
            val foreign = { ch: Channel -> ch.provider == Provider.SamsungTvPlus && !ch.regionOrLang.equals(home, ignoreCase = true) }
            (byName.sortedWith(compareBy({ foreign(it) }, { !it.name.lowercase(Locale.ROOT).startsWith(q) })) + byShow)
                .distinctBy { it.id }.take(200)
        }
    }

    Column(Modifier.fillMaxSize(), verticalArrangement = Arrangement.spacedBy(Tok.SpS)) {
        PageTitle("Search", if (q.length >= 2) "${results.size} channels" else null)
        Row(
            Modifier.fillMaxWidth().padding(horizontal = Tok.SafeH),
            horizontalArrangement = Arrangement.spacedBy(Tok.SpM),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            TextInput(query, { query = it }, "Channel or programme name", Modifier.weight(1f).focusRequester(field))
            AppButton("Speak", {
                val intent = Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH)
                    .putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
                    .putExtra(RecognizerIntent.EXTRA_PROMPT, "Say a channel or programme")
                try {
                    voice.launch(intent)
                } catch (_: ActivityNotFoundException) {
                    vm.showNotice("Voice search isn't available", "Use the keyboard instead.")
                }
            })
        }
        when {
            results.isNotEmpty() -> ChannelGrid(vm, results, epg, settings.favorites, startPadding = Tok.SafeH)
            q.length >= 2 -> EmptyNote("Nothing matches \"${query.trim()}\".")
            else -> EmptyNote("Type at least two letters.")
        }
    }
}

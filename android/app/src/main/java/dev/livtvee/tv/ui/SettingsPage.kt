package dev.livtvee.tv.ui

import android.content.Intent
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.tv.material3.Icon
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.Text
import dev.livtvee.tv.BuildConfig
import dev.livtvee.tv.R
import dev.livtvee.tv.app.AppViewModel
import dev.livtvee.tv.core.DebugLog
import dev.livtvee.tv.core.LogServer
import dev.livtvee.tv.core.LogUpload
import dev.livtvee.tv.core.Quality
import dev.livtvee.tv.ui.components.AppButton
import dev.livtvee.tv.ui.components.AutoFocus
import dev.livtvee.tv.ui.components.LocalTopInset
import dev.livtvee.tv.ui.components.SettingRow
import dev.livtvee.tv.ui.components.SwitchRow
import dev.livtvee.tv.ui.components.TextInput
import dev.livtvee.tv.ui.components.tryFocus
import dev.livtvee.tv.ui.theme.Tok
import java.text.DateFormat
import java.util.Date

private enum class SettingsDialog { Countries, AddPlaylist, AddGuide, SendLog }

@Composable
fun SettingsPage(vm: AppViewModel) {
    val s by vm.settings.collectAsStateWithLifecycle()
    val sources by vm.sources.collectAsStateWithLifecycle()
    val update by vm.update.collectAsStateWithLifecycle()
    val logUpload by vm.logUpload.collectAsStateWithLifecycle()
    var dialog by remember { mutableStateOf<SettingsDialog?>(null) }
    val first = remember { FocusRequester() }
    AutoFocus(first)

    val countries = vm.iptvCountries(s)
    val countryText = when {
        s.iptvCountries == null -> "${vm.regionName(countries.firstOrNull() ?: "")} (this TV's country)"
        countries.isEmpty() -> "Every country"
        countries.size <= 3 -> countries.joinToString(", ") { vm.regionName(it) }
        else -> "${countries.size} countries"
    }

    // tvOS Settings: the app's mark large on the left, the list on the right.
    Row(Modifier.fillMaxSize()) {
    Column(
        Modifier.weight(0.4f).fillMaxHeight().padding(start = Tok.SafeH),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        Box(
            Modifier.size(150.dp).clip(RoundedCornerShape(34.dp)).background(Color(0xFF1C1D26)),
            contentAlignment = Alignment.Center,
        ) {
            Icon(painterResource(R.drawable.ic_launcher_foreground), contentDescription = null, tint = Color.Unspecified, modifier = Modifier.fillMaxSize())
        }
        Text("Settings", style = MaterialTheme.typography.headlineSmall, color = Tok.Text, modifier = Modifier.padding(top = Tok.SpXl))
        Text("livTvee ${BuildConfig.VERSION_NAME}", style = MaterialTheme.typography.bodyMedium, color = Tok.Dim, modifier = Modifier.padding(top = Tok.SpXs))
    }
    LazyColumn(
        Modifier.weight(0.6f).fillMaxHeight(),
        contentPadding = PaddingValues(start = Tok.SpXl, end = Tok.SafeH, top = LocalTopInset.current, bottom = Tok.SafeV),
        verticalArrangement = Arrangement.spacedBy(Tok.SpS),
    ) {
        item { Section("JioTV") }
        item {
            if (vm.jioSignedIn) {
                SettingRow("Sign out of JioTV", vm::jioSignOut, Modifier.focusRequester(first), detail = "Signed in on this TV. Your sign-in is stored encrypted on the device.")
            } else {
                SettingRow("Sign in to JioTV", { vm.open(AppViewModel.Page.JioTv) }, Modifier.focusRequester(first), detail = "Use your Jio mobile number and a code sent by SMS.")
            }
        }
        if (BuildConfig.DEBUG) {
            item {
                SettingRow(
                    "Send log",
                    { dialog = SettingsDialog.SendLog },
                    detail = "Test build only. Shows what happened when a JioTV channel didn't play, without your number or sign-in.",
                )
            }
        }
        if (LogUpload.ready) {
            item {
                SwitchRow(
                    "Send the log automatically",
                    logUpload,
                    vm::setLogUpload,
                    detail = "Test build only. Reports the JioTV channels you play and their errors to the developer.",
                )
            }
        }
        item { Section("Home") }
        item {
            SettingRow(
                "Languages, regions and genres",
                vm::openPreferences,
                detail = "Which languages JioTV and free channels are listed in, which Samsung TV+ regions are shown, and which rows Home shows first.",
                value = when {
                    s.languages.isEmpty() -> "All languages"
                    s.languages.size <= 2 -> s.languages.joinToString(", ")
                    else -> "${s.languages.size} languages"
                },
            )
        }
        item { Section("Playback") }
        item {
            SettingRow(
                "Picture quality",
                { vm.setQuality(Quality.entries[(s.preferredQuality.ordinal + 1) % Quality.entries.size]) },
                detail = "Lower quality uses less data on slow connections.",
                value = s.preferredQuality.label,
            )
        }
        item {
            SwitchRow("Open the last channel at start", s.resumeLastOnLaunch, vm::setResumeLast)
        }

        item { Section("Free channels") }
        item {
            SwitchRow(
                "Free IPTV",
                s.iptvEnabled,
                { on -> vm.updateIptv { it.copy(iptvEnabled = on) } },
                detail = "Public channels listed by iptv-org.",
            )
        }
        if (s.iptvEnabled) {
            item { SettingRow("Countries", { dialog = SettingsDialog.Countries }, value = countryText) }
            item {
                SwitchRow("Hide adult channels", s.iptvHideNsfw, { on -> vm.updateIptv { it.copy(iptvHideNsfw = on) } })
            }
            item {
                SwitchRow(
                    "Find programme guides",
                    s.iptvGuideAuto,
                    { on -> vm.updateIptv { it.copy(iptvGuideAuto = on) } },
                    detail = "Downloads free guides from epgshare01 for the chosen countries.",
                )
            }
        }
        items(s.iptvGuideUrls, key = { "guide:$it" }) { url ->
            SettingRow("Guide: $url", { vm.updateIptv { it.copy(iptvGuideUrls = it.iptvGuideUrls - url) } }, value = "Remove")
        }
        item { SettingRow("Add a guide (XMLTV address)", { dialog = SettingsDialog.AddGuide }) }

        item { Section("Your playlists") }
        items(s.customPlaylists, key = { "pl:" + it.m3uUrl }) { pl ->
            SettingRow(
                pl.name,
                { vm.updateIptv { it.copy(customPlaylists = it.customPlaylists - pl) } },
                detail = pl.m3uUrl,
                value = "Remove",
            )
        }
        item { SettingRow("Add a playlist (M3U address)", { dialog = SettingsDialog.AddPlaylist }) }
        item {
            SettingRow(
                "Reload all channels",
                vm::refresh,
                detail = "Samsung TV Plus: ${sources.samsung.size} channels · Free IPTV: ${sources.iptv.size} channels",
            )
        }
        sources.iptvWarnings.forEach { w ->
            item { Text(w, style = MaterialTheme.typography.bodyMedium, color = Tok.Amber, modifier = Modifier.padding(horizontal = Tok.SpL)) }
        }

        item { Section("Reminders") }
        if (s.reminders.isEmpty()) {
            item { Note("None. Pick a programme in the Guide and choose Remind me.") }
        }
        items(s.reminders, key = { "r:" + it.channelId + it.startMs }) { r ->
            val whenText = DateFormat.getDateTimeInstance(DateFormat.MEDIUM, DateFormat.SHORT).format(Date(r.startMs))
            SettingRow(r.title, { vm.removeReminder(r) }, detail = "${r.channelName} · $whenText", value = "Remove")
        }

        item { Section("Library") }
        item { SettingRow("Clear favourites", vm::clearFavorites, value = "${s.favorites.size}") }
        item { SettingRow("Clear recently watched", vm::clearRecents, value = "${s.recent.size}") }
        item { SettingRow("Clear reminders", vm::clearReminders, value = "${s.reminders.size}") }

        item { Section("Updates") }
        item {
            when (val u = update) {
                is AppViewModel.Update.Available -> SettingRow(
                    "Install livTvee ${u.info.version}",
                    vm::installUpdate,
                    detail = "You have ${BuildConfig.VERSION_NAME}. " +
                        (if (u.info.sizeBytes > 0) "%.1f MB. ".format(u.info.sizeBytes / 1_048_576.0) else "") +
                        "Downloads from GitHub and opens the installer.",
                    value = "Update",
                )
                is AppViewModel.Update.Downloading -> SettingRow(
                    "Downloading livTvee ${u.info.version}",
                    {},
                    detail = "The installer opens when the download is done.",
                    value = "${(u.progress * 100).toInt()} %",
                )
                else -> SettingRow(
                    "Check for updates",
                    { vm.checkForUpdate() },
                    detail = when (u) {
                        is AppViewModel.Update.Failed -> u.message
                        AppViewModel.Update.UpToDate -> "livTvee ${BuildConfig.VERSION_NAME} is the newest version."
                        else -> "New versions are published on GitHub."
                    },
                    value = if (u is AppViewModel.Update.Checking) "Checking…" else null,
                )
            }
        }
        item {
            SwitchRow(
                "Check for updates automatically",
                s.updateChecks,
                vm::setUpdateChecks,
                detail = "When livTvee starts, and tells you when a new version is out.",
            )
        }

        item { Section("About") }
        item {
            Note(
                "livTvee ${BuildConfig.VERSION_NAME} for Android TV. Free and open source (MIT). " +
                    "Channels come from JioTV, Samsung TV Plus and iptv-org; livTvee hosts no streams.",
            )
        }
    }
    }

    when (dialog) {
        SettingsDialog.Countries -> CountriesDialog(vm, s.iptvCountries, sources.iptvCountries) { dialog = null }
        SettingsDialog.AddPlaylist -> AddressDialog(
            title = "Add a playlist",
            withName = true,
            onAdd = { name, url -> vm.addPlaylist(name, url, null) },
            onDismiss = { dialog = null },
        )
        SettingsDialog.AddGuide -> AddressDialog(
            title = "Add a programme guide",
            withName = false,
            onAdd = { _, url -> vm.updateIptv { it.copy(iptvGuideUrls = (it.iptvGuideUrls + url.trim()).distinct()) } },
            onDismiss = { dialog = null },
        )
        SettingsDialog.SendLog -> SendLogDialog { dialog = null }
        null -> Unit
    }
}

@Composable
private fun Section(title: String) {
    Text(
        title,
        style = MaterialTheme.typography.titleMedium,
        color = Tok.Text2,
        modifier = Modifier.padding(top = Tok.SpL, start = Tok.SpL),
    )
}

@Composable
private fun Note(text: String) {
    Text(text, style = MaterialTheme.typography.bodyMedium, color = Tok.Text2, modifier = Modifier.padding(horizontal = Tok.SpL))
}

@Composable
private fun DialogPanel(content: @Composable () -> Unit) {
    Column(
        Modifier
            .width(560.dp)
            .clip(RoundedCornerShape(Tok.RL))
            .background(Tok.Popover)
            .padding(Tok.SpXl),
        verticalArrangement = Arrangement.spacedBy(Tok.SpM),
    ) { content() }
}

/** Debug builds: read the log, share it, or open it on a phone on the same Wi-Fi. */
@Composable
private fun SendLogDialog(onDismiss: () -> Unit) {
    val context = LocalContext.current
    val log = remember { DebugLog.text() }
    val server = remember { LogServer(DebugLog::text) }
    DisposableEffect(Unit) { onDispose(server::close) }
    var shareFailed by remember { mutableStateOf(false) }
    val first = remember { FocusRequester() }
    LaunchedEffect(Unit) { first.tryFocus() }
    Dialog(onDismissRequest = onDismiss) {
        DialogPanel {
            Text("Send log", style = MaterialTheme.typography.headlineSmall, color = Tok.Text)
            server.address?.let {
                Text("On a phone on the same Wi-Fi, open this address and download the log:", style = MaterialTheme.typography.bodyMedium, color = Tok.Text2)
                Text(it, style = MaterialTheme.typography.titleLarge, color = Tok.Text)
            }
            Text(
                if (shareFailed) "No app on this device can share it. Use a phone, or take a photo of this screen." else "Keep this screen open until you have it.",
                style = MaterialTheme.typography.bodyMedium,
                color = if (shareFailed) Tok.Amber else Tok.Text2,
            )
            // The newest lines, so a photo of the TV is enough.
            Text(
                log.lines().takeLast(14).joinToString("\n"),
                style = MaterialTheme.typography.bodySmall,
                color = Tok.Text2,
                modifier = Modifier.heightIn(max = 230.dp).verticalScroll(rememberScrollState(Int.MAX_VALUE)),
            )
            Row(horizontalArrangement = Arrangement.spacedBy(Tok.SpM)) {
                AppButton("Share", {
                    val send = Intent(Intent.ACTION_SEND).setType("text/plain")
                        .putExtra(Intent.EXTRA_SUBJECT, "livTvee log").putExtra(Intent.EXTRA_TEXT, DebugLog.text())
                    shareFailed = context.packageManager.queryIntentActivities(send, 0).isEmpty() ||
                        runCatching { context.startActivity(Intent.createChooser(send, "Send log")) }.isFailure
                }, Modifier.focusRequester(first))
                AppButton("Close", onDismiss)
            }
        }
    }
}

@Composable
private fun CountriesDialog(
    vm: AppViewModel,
    current: List<String>?,
    all: List<Pair<String, String>>,
    onDismiss: () -> Unit,
) {
    var chosen by remember { mutableStateOf(vm.iptvCountries().toSet()) }
    val first = remember { FocusRequester() }
    LaunchedEffect(Unit) { first.tryFocus() }
    Dialog(onDismissRequest = onDismiss) {
        DialogPanel {
            Text("Countries for free channels", style = MaterialTheme.typography.headlineSmall, color = Tok.Text)
            Text(
                "${chosen.size} chosen. More countries take longer to load.",
                style = MaterialTheme.typography.bodyMedium,
                color = Tok.Text2,
            )
            Row(horizontalArrangement = Arrangement.spacedBy(Tok.SpM)) {
                AppButton("Save", {
                    vm.updateIptv { it.copy(iptvCountries = chosen.sorted()) }
                    onDismiss()
                }, Modifier.focusRequester(first))
                if (current != null) {
                    AppButton("Use this TV's country", {
                        vm.updateIptv { it.copy(iptvCountries = null) }
                        onDismiss()
                    })
                }
                AppButton("Cancel", onDismiss)
            }
            LazyColumn(Modifier.heightIn(max = 300.dp).fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(Tok.SpXs)) {
                // Chosen countries first, so they're easy to untick.
                items(all.sortedBy { it.first !in chosen }, key = { it.first }) { (code, name) ->
                    SwitchRow(name, code in chosen, { on -> chosen = if (on) chosen + code else chosen - code })
                }
            }
        }
    }
}

@Composable
private fun AddressDialog(
    title: String,
    withName: Boolean,
    onAdd: (String, String) -> Unit,
    onDismiss: () -> Unit,
) {
    var name by remember { mutableStateOf("") }
    var url by remember { mutableStateOf("") }
    var error by remember { mutableStateOf<String?>(null) }
    val first = remember { FocusRequester() }
    LaunchedEffect(Unit) { first.tryFocus() }
    val submit = {
        val u = url.trim()
        if (!(u.startsWith("http://") || u.startsWith("https://"))) {
            error = "Enter an address that starts with http:// or https://."
        } else {
            onAdd(name.trim(), u)
            onDismiss()
        }
    }
    Dialog(onDismissRequest = onDismiss) {
        DialogPanel {
            Text(title, style = MaterialTheme.typography.headlineSmall, color = Tok.Text)
            if (withName) TextInput(name, { name = it }, "Name (optional)", Modifier.focusRequester(first))
            TextInput(
                url,
                {
                    url = it
                    error = null
                },
                "https://…",
                if (withName) Modifier else Modifier.focusRequester(first),
                keyboard = KeyboardType.Uri,
                onDone = submit,
            )
            error?.let { Text(it, style = MaterialTheme.typography.bodyMedium, color = Tok.LiveRed) }
            Row(horizontalArrangement = Arrangement.spacedBy(Tok.SpM)) {
                AppButton("Add", submit)
                AppButton("Cancel", onDismiss)
            }
        }
    }
}

package dev.livtvee.tv.app

import android.app.Application
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import dev.livtvee.tv.core.AppSettings
import dev.livtvee.tv.core.Channel
import dev.livtvee.tv.core.CustomPlaylist
import dev.livtvee.tv.core.EpgProgram
import dev.livtvee.tv.core.Http
import dev.livtvee.tv.core.Provider
import dev.livtvee.tv.core.Quality
import dev.livtvee.tv.core.Reminder
import dev.livtvee.tv.core.Store
import dev.livtvee.tv.playback.PlayerHost
import dev.livtvee.tv.providers.IptvOrg
import dev.livtvee.tv.providers.Samsung
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.text.DateFormat
import java.util.Date
import java.util.Locale

/** The app's state and actions: the Android side of the desktop `LivTveeApp` + `UiMsg`. */
class AppViewModel(app: Application) : AndroidViewModel(app) {
    /** Pages in the side menu (the desktop app's tabs). */
    enum class Page(val label: String) {
        Home("Home"),
        Guide("Guide"),
        Search("Search"),
        JioTv("JioTV"),
        Samsung("Samsung TV+"),
        Iptv("Free IPTV"),
        Hd("HD channels"),
        Favourites("Favourites"),
        Settings("Settings"),
    }

    /** Sleep timer choices, in the order the button cycles through them (`SLEEP_CYCLE`). */
    sealed interface Sleep {
        data object Off : Sleep
        data class Minutes(val minutes: Int) : Sleep
        data object EndOfProgramme : Sleep

        companion object {
            val cycle: List<Sleep> = listOf(Off, Minutes(15), Minutes(30), Minutes(60), Minutes(90), EndOfProgramme)
        }
    }

    /** A notice in the corner, optionally with one button. */
    data class Notice(
        val title: String,
        val message: String,
        val actionLabel: String? = null,
        val action: (() -> Unit)? = null,
        val seconds: Int = 4,
        val id: Long = System.nanoTime(),
    )

    data class Sources(
        val samsung: List<Channel> = emptyList(),
        val samsungHeaders: Map<String, String> = emptyMap(),
        val samsungRegions: List<Pair<String, String>> = emptyList(),
        val iptv: List<Channel> = emptyList(),
        val iptvCountries: List<Pair<String, String>> = emptyList(),
        val iptvWarnings: List<String> = emptyList(),
        val loadingSamsung: Boolean = true,
        val loadingIptv: Boolean = true,
    ) {
        val all: List<Channel> get() = samsung + iptv
    }

    private val store = Store(app.filesDir)
    val player = PlayerHost(app)
    private val reminders = ReminderScheduler(app)

    /** The TV's country ("IN"), used to put local channels first. */
    val homeCountry: String = Locale.getDefault().country.uppercase()

    private val _settings = MutableStateFlow(store.loadSettings())
    val settings: StateFlow<AppSettings> = _settings.asStateFlow()

    private val _sources = MutableStateFlow(Sources())
    val sources: StateFlow<Sources> = _sources.asStateFlow()

    private val _epg = MutableStateFlow<Map<String, List<EpgProgram>>>(emptyMap())
    val epg: StateFlow<Map<String, List<EpgProgram>>> = _epg.asStateFlow()

    private val _page = MutableStateFlow(Page.Home)
    val page: StateFlow<Page> = _page.asStateFlow()

    private val _playerOpen = MutableStateFlow(false)
    val playerOpen: StateFlow<Boolean> = _playerOpen.asStateFlow()

    private val _current = MutableStateFlow<Channel?>(null)
    val current: StateFlow<Channel?> = _current.asStateFlow()

    private val _notice = MutableStateFlow<Notice?>(null)
    val notice: StateFlow<Notice?> = _notice.asStateFlow()

    /** Digits typed on the remote ("CH 12"), tuned 1.5 s after the last one. */
    private val _digits = MutableStateFlow("")
    val digits: StateFlow<String> = _digits.asStateFlow()

    private val _sleep = MutableStateFlow<Sleep>(Sleep.Off)
    val sleep: StateFlow<Sleep> = _sleep.asStateFlow()

    /** When the sleep timer stops playback (epoch ms), or null. */
    private val _sleepAt = MutableStateFlow<Long?>(null)
    val sleepAt: StateFlow<Long?> = _sleepAt.asStateFlow()

    private var digitsJob: Job? = null
    private var noticeJob: Job? = null
    private var playJob: Job? = null
    private var iptvJob: Job? = null
    private var sleepJob: Job? = null

    init {
        refresh()
        startReminderTicker()
        val s = _settings.value
        if (s.resumeLastOnLaunch) s.lastChannelId?.let(::playWhenLoaded)
    }

    // ---- sources -----------------------------------------------------------------------

    fun refresh() {
        loadSamsung()
        loadIptv()
    }

    /** Countries the free channels load for; by default the TV's own. */
    fun iptvCountries(s: AppSettings = _settings.value): List<String> =
        s.iptvCountries ?: listOfNotNull(homeCountry.takeIf { it.length == 2 })

    private fun loadSamsung() = viewModelScope.launch {
        _sources.update { it.copy(loadingSamsung = true) }
        try {
            val cat = Samsung.fetchChannels()
            // Local channels first, then the rest (the same channel can be listed in several regions).
            val seen = HashSet<String>()
            val ordered = (cat.channels.filter { it.regionOrLang == homeCountry } + cat.channels).filter { seen.add(it.id) }
            _sources.update {
                it.copy(samsung = ordered, samsungHeaders = cat.headers, samsungRegions = cat.regions, loadingSamsung = false)
            }
            mergeEpg(cat.inlineEpg)
            launch {
                runCatching { Samsung.fetchEpg(getApplication<Application>().cacheDir, "all") }.onSuccess(::mergeEpg)
            }
        } catch (e: Exception) {
            _sources.update { it.copy(loadingSamsung = false) }
            showNotice("Samsung TV Plus didn't load", "${Http.describe(e).replaceFirstChar { it.uppercase() }}.")
        }
    }

    private fun loadIptv() {
        iptvJob?.cancel()
        iptvJob = viewModelScope.launch {
            val s = _settings.value
            _sources.update { it.copy(loadingIptv = true) }
            val dir = getApplication<Application>().cacheDir
            val countries = iptvCountries(s)
            val cat = IptvOrg.fetchCatalog(IptvOrg.Request(s.iptvEnabled, countries, s.iptvHideNsfw, s.customPlaylists, dir))
            _sources.update {
                it.copy(iptv = cat.channels, iptvCountries = cat.countries, iptvWarnings = cat.warnings, loadingIptv = false)
            }
            mergeEpg(cat.epg)
            if (s.iptvEnabled && (s.iptvGuideAuto || s.iptvGuideUrls.isNotEmpty())) {
                // A guide that fails only leaves channels without schedules.
                runCatching {
                    IptvOrg.fetchGuide(IptvOrg.GuideRequest(s.iptvGuideAuto, countries, s.iptvGuideUrls, dir), cat.guideIndex)
                }.onSuccess { mergeEpg(it.epg) }
            }
        }
    }

    /** New guide data replaces a channel's list only when it has programmes. */
    private fun mergeEpg(more: Map<String, List<EpgProgram>>) {
        if (more.isEmpty()) return
        _epg.update { cur -> HashMap(cur).apply { more.forEach { (k, v) -> if (v.isNotEmpty()) put(k, v) } } }
    }

    fun nowAndNext(channelId: String, nowMs: Long = System.currentTimeMillis()): Pair<EpgProgram?, EpgProgram?> {
        val list = _epg.value[channelId] ?: return null to null
        val i = list.indexOfFirst { it.isLiveAt(nowMs) }
        return if (i < 0) null to list.firstOrNull { it.startMs > nowMs } else list[i] to list.getOrNull(i + 1)
    }

    fun channelsFor(page: Page): List<Channel> {
        val s = _sources.value
        return when (page) {
            Page.Samsung -> s.samsung
            Page.Iptv -> s.iptv
            Page.Hd -> s.all.filter { it.isHd }
            Page.Favourites -> channelsById(_settings.value.favorites)
            else -> emptyList()
        }
    }

    /** Readable names for region codes: Samsung regions and iptv-org countries. */
    fun regionName(code: String): String {
        val s = _sources.value
        return s.samsungRegions.firstOrNull { it.first.equals(code, ignoreCase = true) }?.second
            ?: s.iptvCountries.firstOrNull { it.first.equals(code, ignoreCase = true) }?.second
            ?: code
    }

    fun channelsById(ids: List<String>): List<Channel> {
        val byId = _sources.value.all.associateBy { it.id }
        return ids.mapNotNull(byId::get)
    }

    // ---- navigation --------------------------------------------------------------------

    fun open(page: Page) {
        _page.value = page
    }

    // ---- playback ----------------------------------------------------------------------

    fun play(channel: Channel) {
        _current.value = channel
        _playerOpen.value = true
        val quality = _settings.value.preferredQuality
        playJob?.cancel()
        if (channel.provider == Provider.SamsungTvPlus) {
            val headers = Samsung.streamHeaders(_sources.value.samsungHeaders)
            player.showTuning()
            playJob = viewModelScope.launch {
                val resolved = Http.finalUrl(channel.streamUrl, headers)
                if (_current.value?.id == channel.id) player.play(channel, quality, headers, resolved)
            }
        } else {
            player.play(channel, quality)
        }
        updateSettings { s ->
            s.copy(
                recent = (listOf(channel.id) + s.recent.filter { it != channel.id }).take(AppSettings.MAX_RECENT),
                lastChannelId = channel.id,
            )
        }
        if (_sleep.value == Sleep.EndOfProgramme) setSleep(Sleep.EndOfProgramme)
    }

    /** Plays [channelId] as soon as the catalogue that has it loads (debug autoplay, resume on launch). */
    fun playWhenLoaded(channelId: String) {
        viewModelScope.launch {
            val ch = sources.first { s -> s.all.any { it.id == channelId } || (!s.loadingSamsung && !s.loadingIptv) }
                .all.firstOrNull { it.id == channelId }
            if (ch != null) play(ch) else showNotice("Channel not found", "It isn't in any channel list that loaded.")
        }
    }

    fun closePlayer() {
        playJob?.cancel()
        player.stop()
        _playerOpen.value = false
    }

    /** Channel up/down within the current channel's provider list. */
    fun zap(step: Int) {
        val cur = _current.value ?: return
        val list = when (cur.provider) {
            Provider.SamsungTvPlus -> _sources.value.samsung
            Provider.Iptv -> _sources.value.iptv
            Provider.JioTv -> emptyList()
        }.ifEmpty { return }
        val i = list.indexOfFirst { it.id == cur.id }
        play(list[Math.floorMod((if (i < 0) 0 else i) + step, list.size)])
    }

    fun typeDigit(d: Int) {
        if (_digits.value.length >= 4) return
        _digits.value += d.toString()
        digitsJob?.cancel()
        digitsJob = viewModelScope.launch {
            delay(1500)
            val n = _digits.value.toIntOrNull()
            _digits.value = ""
            if (n != null) playNumber(n)
        }
    }

    private fun playNumber(n: Int) {
        val prefer = _current.value?.provider ?: when (_page.value) {
            Page.Iptv -> Provider.Iptv
            else -> Provider.SamsungTvPlus
        }
        val all = _sources.value.all
        val found = all.firstOrNull { it.provider == prefer && it.channelNo == n } ?: all.firstOrNull { it.channelNo == n }
        if (found != null) play(found) else showNotice("No channel $n", "No loaded channel has that number.")
    }

    fun setQuality(q: Quality) {
        updateSettings { it.copy(preferredQuality = q) }
        player.applyQuality(q)
    }

    // ---- sleep timer -------------------------------------------------------------------

    fun cycleSleep() {
        val i = Sleep.cycle.indexOf(_sleep.value)
        setSleep(Sleep.cycle[(i + 1) % Sleep.cycle.size])
    }

    fun setSleep(choice: Sleep) {
        _sleep.value = choice
        sleepJob?.cancel()
        val now = System.currentTimeMillis()
        val at = when (choice) {
            Sleep.Off -> null
            is Sleep.Minutes -> now + choice.minutes * 60_000L
            Sleep.EndOfProgramme -> _current.value?.let { nowAndNext(it.id).first?.endMs }
        }
        if (choice == Sleep.EndOfProgramme && at == null) {
            showNotice("Sleep timer", "This channel has no guide, so pick a number of minutes.")
        }
        _sleepAt.value = at
        if (at == null) return
        sleepJob = viewModelScope.launch {
            val warnAt = at - 60_000
            if (System.currentTimeMillis() < warnAt) delay(warnAt - System.currentTimeMillis())
            showNotice("Sleep timer", "Playback stops in one minute.", "Keep watching", { setSleep(Sleep.Off) }, seconds = 60)
            delay((at - System.currentTimeMillis()).coerceAtLeast(0))
            _sleep.value = Sleep.Off
            _sleepAt.value = null
            if (_playerOpen.value) {
                closePlayer()
                showNotice("Sleep timer", "Playback stopped.")
            }
        }
    }

    // ---- reminders ---------------------------------------------------------------------

    fun hasReminder(channelId: String, startMs: Long) =
        _settings.value.reminders.any { it.channelId == channelId && it.startMs == startMs }

    fun toggleReminder(ch: Channel, prog: EpgProgram) {
        if (hasReminder(ch.id, prog.startMs)) {
            val r = _settings.value.reminders.first { it.channelId == ch.id && it.startMs == prog.startMs }
            updateSettings { s -> s.copy(reminders = s.reminders - r) }
            reminders.cancel(r)
            showNotice("Reminder removed", prog.title)
            return
        }
        if (prog.startMs <= System.currentTimeMillis()) return
        val r = Reminder(ch.id, ch.name, prog.title, prog.startMs)
        updateSettings { s -> s.copy(reminders = (s.reminders + r).sortedBy { it.startMs }) }
        reminders.schedule(r)
        val whenText = DateFormat.getDateTimeInstance(DateFormat.MEDIUM, DateFormat.SHORT).format(Date(prog.startMs))
        showNotice("Reminder set", "${prog.title} on ${ch.name}, $whenText.")
    }

    fun removeReminder(r: Reminder) {
        updateSettings { s -> s.copy(reminders = s.reminders - r) }
        reminders.cancel(r)
    }

    /**
     * While the app is open, raise reminders whose programme starts within a minute (or started
     * up to 10 minutes ago), then forget them. The system alarm covers the app being closed.
     */
    private fun startReminderTicker() = viewModelScope.launch {
        while (isActive) {
            val now = System.currentTimeMillis()
            val due = _settings.value.reminders.firstOrNull { it.startMs <= now + 60_000 }
            if (due != null) {
                updateSettings { s -> s.copy(reminders = s.reminders - due) }
                reminders.cancel(due)
                if (due.startMs >= now - 10 * 60_000) {
                    val starts = if (due.startMs > now) "starts in a minute" else "has started"
                    showNotice(
                        "Reminder",
                        "${due.title} $starts on ${due.channelName}.",
                        "Watch now",
                        { playWhenLoaded(due.channelId) },
                        seconds = 120,
                    )
                }
                continue
            }
            delay(15_000)
        }
    }

    // ---- library and settings ----------------------------------------------------------

    fun isFavorite(id: String) = id in _settings.value.favorites

    fun toggleFavorite(ch: Channel) {
        val adding = ch.id !in _settings.value.favorites
        updateSettings { s -> s.copy(favorites = if (adding) s.favorites + ch.id else s.favorites - ch.id) }
        showNotice(if (adding) "Added to Favourites" else "Removed from Favourites", ch.name)
    }

    fun clearFavorites() = updateSettings { it.copy(favorites = emptyList()) }.also { showNotice("Favourites cleared", "") }
    fun clearRecents() = updateSettings { it.copy(recent = emptyList()) }.also { showNotice("Recently watched cleared", "") }
    fun clearReminders() {
        _settings.value.reminders.forEach(reminders::cancel)
        updateSettings { it.copy(reminders = emptyList()) }
        showNotice("Reminders cleared", "")
    }

    fun setResumeLast(on: Boolean) = updateSettings { it.copy(resumeLastOnLaunch = on) }

    /** Changes that alter the free channel list reload it. */
    fun updateIptv(change: (AppSettings) -> AppSettings) {
        updateSettings(change)
        loadIptv()
    }

    fun addPlaylist(name: String, url: String, guide: String?) = updateIptv { s ->
        s.copy(customPlaylists = s.customPlaylists + CustomPlaylist(name.ifBlank { "My playlist" }, url.trim(), guide?.trim()?.ifBlank { null }))
    }

    fun showNotice(
        title: String,
        message: String,
        actionLabel: String? = null,
        action: (() -> Unit)? = null,
        seconds: Int = 4,
    ) {
        val n = Notice(title, message, actionLabel, action, seconds)
        _notice.value = n
        noticeJob?.cancel()
        noticeJob = viewModelScope.launch {
            delay(seconds * 1000L)
            if (_notice.value?.id == n.id) _notice.value = null
        }
    }

    fun dismissNotice() {
        _notice.value = null
    }

    private fun updateSettings(change: (AppSettings) -> AppSettings) {
        val next = change(_settings.value)
        _settings.value = next
        viewModelScope.launch { withContext(Dispatchers.IO) { store.saveSettings(next) } }
    }

    override fun onCleared() {
        player.release()
    }
}

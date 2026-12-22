package dev.livtvee.tv.app

import android.app.Application
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import dev.livtvee.tv.core.AppSettings
import dev.livtvee.tv.core.Channel
import dev.livtvee.tv.core.EpgProgram
import dev.livtvee.tv.core.Http
import dev.livtvee.tv.core.Provider
import dev.livtvee.tv.core.Quality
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
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.util.Locale

/** The app's state and actions: the Android side of the desktop `LivTveeApp` + `UiMsg`. */
class AppViewModel(app: Application) : AndroidViewModel(app) {
    enum class Screen { Home, Player }

    data class Sources(
        val samsung: List<Channel> = emptyList(),
        val samsungHeaders: Map<String, String> = emptyMap(),
        val samsungRegions: List<Pair<String, String>> = emptyList(),
        val iptv: List<Channel> = emptyList(),
        val iptvCountries: List<Pair<String, String>> = emptyList(),
        val loadingSamsung: Boolean = true,
        val loadingIptv: Boolean = true,
    ) {
        val all: List<Channel> get() = samsung + iptv
    }

    private val store = Store(app.filesDir)
    val player = PlayerHost(app)

    /** The TV's country ("IN"), used to put local channels first. */
    val homeCountry: String = Locale.getDefault().country.uppercase()

    private val _settings = MutableStateFlow(store.loadSettings())
    val settings: StateFlow<AppSettings> = _settings.asStateFlow()

    private val _sources = MutableStateFlow(Sources())
    val sources: StateFlow<Sources> = _sources.asStateFlow()

    private val _epg = MutableStateFlow<Map<String, List<EpgProgram>>>(emptyMap())
    val epg: StateFlow<Map<String, List<EpgProgram>>> = _epg.asStateFlow()

    private val _screen = MutableStateFlow(Screen.Home)
    val screen: StateFlow<Screen> = _screen.asStateFlow()

    private val _current = MutableStateFlow<Channel?>(null)
    val current: StateFlow<Channel?> = _current.asStateFlow()

    private val _toast = MutableStateFlow<String?>(null)
    val toast: StateFlow<String?> = _toast.asStateFlow()

    /** Digits typed on the remote ("CH 12"), tuned 1.5 s after the last one. */
    private val _digits = MutableStateFlow("")
    val digits: StateFlow<String> = _digits.asStateFlow()
    private var digitsJob: Job? = null
    private var toastJob: Job? = null

    init {
        refresh()
    }

    fun refresh() {
        loadSamsung()
        loadIptv()
    }

    private fun iptvCountries(s: AppSettings): List<String> =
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
            showToast("Samsung TV Plus didn't load: ${Http.describe(e)}.")
        }
    }

    private fun loadIptv() = viewModelScope.launch {
        val s = _settings.value
        _sources.update { it.copy(loadingIptv = true) }
        val dir = getApplication<Application>().cacheDir
        val countries = iptvCountries(s)
        val cat = IptvOrg.fetchCatalog(IptvOrg.Request(s.iptvEnabled, countries, s.iptvHideNsfw, s.customPlaylists, dir))
        _sources.update { it.copy(iptv = cat.channels, iptvCountries = cat.countries, loadingIptv = false) }
        mergeEpg(cat.epg)
        if (cat.warnings.isNotEmpty() && cat.channels.isEmpty()) showToast("Free channels didn't load: ${cat.warnings.first()}.")
        if (s.iptvEnabled && (s.iptvGuideAuto || s.iptvGuideUrls.isNotEmpty())) {
            // A guide that fails only leaves channels without schedules.
            runCatching {
                IptvOrg.fetchGuide(IptvOrg.GuideRequest(s.iptvGuideAuto, countries, s.iptvGuideUrls, dir), cat.guideIndex)
            }.onSuccess { mergeEpg(it.epg) }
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

    // ---- playback ----------------------------------------------------------------------

    private var playJob: Job? = null

    fun play(channel: Channel) {
        _current.value = channel
        _screen.value = Screen.Player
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
    }

    /** Plays [channelId] as soon as the catalogue that has it loads (debug autoplay, resume on launch). */
    fun playWhenLoaded(channelId: String) {
        viewModelScope.launch {
            val ch = sources.first { s -> s.all.any { it.id == channelId } || (!s.loadingSamsung && !s.loadingIptv) }
                .all.firstOrNull { it.id == channelId }
            if (ch != null) play(ch) else showToast("Channel $channelId isn't in any loaded list.")
        }
    }

    fun closePlayer() {
        player.stop()
        _screen.value = Screen.Home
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
        val prefer = _current.value?.provider ?: Provider.SamsungTvPlus
        val all = _sources.value.all
        val found = all.firstOrNull { it.provider == prefer && it.channelNo == n } ?: all.firstOrNull { it.channelNo == n }
        if (found != null) play(found) else showToast("No channel $n.")
    }

    fun setQuality(q: Quality) {
        updateSettings { it.copy(preferredQuality = q) }
        player.applyQuality(q)
    }

    // ---- library -----------------------------------------------------------------------

    fun isFavorite(id: String) = id in _settings.value.favorites

    fun toggleFavorite(ch: Channel) {
        val adding = ch.id !in _settings.value.favorites
        updateSettings { s -> s.copy(favorites = if (adding) s.favorites + ch.id else s.favorites - ch.id) }
        showToast(if (adding) "Added ${ch.name} to Favourites." else "Removed ${ch.name} from Favourites.")
    }

    fun channelsById(ids: List<String>): List<Channel> {
        val byId = _sources.value.all.associateBy { it.id }
        return ids.mapNotNull(byId::get)
    }

    fun showToast(text: String) {
        _toast.value = text
        toastJob?.cancel()
        toastJob = viewModelScope.launch {
            delay(3500)
            _toast.value = null
        }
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

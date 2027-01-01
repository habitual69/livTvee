package dev.livtvee.tv.app

import android.app.Application
import android.content.Context
import android.os.Build
import android.os.SystemClock
import android.util.Log
import androidx.core.content.edit
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import dev.livtvee.tv.BuildConfig
import dev.livtvee.tv.core.AppSettings
import androidx.media3.datasource.okhttp.OkHttpDataSource
import dev.livtvee.tv.core.Channel
import dev.livtvee.tv.core.Genres
import dev.livtvee.tv.core.CredentialStore
import dev.livtvee.tv.core.JioCredentials
import dev.livtvee.tv.core.CustomPlaylist
import dev.livtvee.tv.core.DebugLog
import dev.livtvee.tv.core.EpgProgram
import dev.livtvee.tv.core.Http
import dev.livtvee.tv.core.LogUpload
import dev.livtvee.tv.core.Provider
import dev.livtvee.tv.core.Quality
import dev.livtvee.tv.core.Reminder
import dev.livtvee.tv.core.Store
import dev.livtvee.tv.playback.JioDrmCallback
import dev.livtvee.tv.playback.JioInterceptor
import dev.livtvee.tv.playback.PlayerHost
import dev.livtvee.tv.providers.jiotv.HdneaCache
import dev.livtvee.tv.providers.jiotv.JioApi
import dev.livtvee.tv.providers.jiotv.JioAuth
import dev.livtvee.tv.providers.jiotv.JioConst
import dev.livtvee.tv.providers.jiotv.JioSdk
import dev.livtvee.tv.providers.jiotv.JioTokenStore
import dev.livtvee.tv.providers.jiotv.SESSION_ENDED_MSG
import dev.livtvee.tv.providers.jiotv.SUBSCRIPTION_REQUIRED_MSG
import dev.livtvee.tv.providers.jiotv.VerifyOtpOutcome
import dev.livtvee.tv.providers.IptvOrg
import dev.livtvee.tv.providers.Samsung
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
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

    /** Where the in-app update is. */
    sealed interface Update {
        data object Idle : Update
        data object Checking : Update
        data object UpToDate : Update
        data class Available(val info: UpdateInfo) : Update
        data class Downloading(val info: UpdateInfo, val progress: Float) : Update
        data class Failed(val message: String) : Update
    }

    data class Sources(
        val samsung: List<Channel> = emptyList(),
        val samsungHeaders: Map<String, String> = emptyMap(),
        val samsungRegions: List<Pair<String, String>> = emptyList(),
        val iptv: List<Channel> = emptyList(),
        val iptvCountries: List<Pair<String, String>> = emptyList(),
        val iptvWarnings: List<String> = emptyList(),
        val loadingSamsung: Boolean = true,
        val loadingIptv: Boolean = true,
        val jio: List<Channel> = emptyList(),
        val loadingJio: Boolean = false,
    ) {
        val all: List<Channel> get() = jio + samsung + iptv
    }

    /** Where the JioTV sign-in is: number, then code, then (sometimes) the device limit. */
    data class JioSignIn(
        val phone: String = "",
        val otpSent: Boolean = false,
        val deviceLimit: Boolean = false,
        val busy: Boolean = false,
        /** A line under the form; [ok] colours it green. */
        val message: String? = null,
        val ok: Boolean = false,
    )

    private val store = Store(app.filesDir)
    val player = PlayerHost(app)
    private val reminders = ReminderScheduler(app)

    // JioTV: tokens encrypted on the device; per-channel CDN tokens for the player.
    private val jioStore = CredentialStore(app.filesDir)
    val jioAuth = JioAuth(
        object : JioTokenStore {
            override fun load() = jioStore.load()
            override fun save(c: JioCredentials) = jioStore.save(c)
            override fun clear() = jioStore.clear()
        },
        store.deviceId(),
        deviceName = "${Build.BRAND} ${Build.MODEL}",
        productName = Build.PRODUCT ?: "android",
    )
    private val jioApi = JioApi(jioAuth)
    private val jioTokens = HdneaCache()
    private val jioSdk = JioSdk(jioAuth, jioApi, Build.VERSION.RELEASE ?: "13", "${Build.MANUFACTURER} ${Build.MODEL}")

    private val _jioSignIn = MutableStateFlow(JioSignIn())
    val jioSignIn: StateFlow<JioSignIn> = _jioSignIn.asStateFlow()

    /** The TV's country ("IN"), used to put local channels first. */
    /**
     * The TV's country for free channels. Many Indian TVs run in English (US), so an Indian time
     * zone counts as India whatever the language setting says.
     */
    val homeCountry: String = homeCountryOf(Locale.getDefault().country, java.util.TimeZone.getDefault().id)

    private val _settings = MutableStateFlow(store.loadSettings())
    val settings: StateFlow<AppSettings> = _settings.asStateFlow()

    private val _sources = MutableStateFlow(Sources())
    val sources: StateFlow<Sources> = _sources.asStateFlow()

    private val _epg = MutableStateFlow<Map<String, List<EpgProgram>>>(emptyMap())
    val epg: StateFlow<Map<String, List<EpgProgram>>> = _epg.asStateFlow()

    /** The language and genre questions are on screen (first run, or reopened from Settings). */
    private val _prefsOpen = MutableStateFlow(!_settings.value.prefsDone)
    val prefsOpen: StateFlow<Boolean> = _prefsOpen.asStateFlow()

    fun openPreferences() {
        _prefsOpen.value = true
    }

    /** Saves the answers (empty lists: no preference) and closes the questions. */
    fun savePreferences(languages: List<String>, genres: List<String>, samsungRegions: List<String>) {
        updateSettings {
            it.copy(
                prefsDone = true,
                languages = languages,
                genres = genres,
                samsungRegions = samsungRegions.ifEmpty { listOf(ALL_REGIONS) },
            )
        }
        _sources.update { it.copy(samsung = samsungShown()) }
        _prefsOpen.value = false
    }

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
    private var logJob: Job? = null

    /** Test builds: whether the JioTV log is sent to the developer (Settings turns it off). */
    private val testPrefs = app.getSharedPreferences("test_build", Context.MODE_PRIVATE)
    private val _logUpload = MutableStateFlow(testPrefs.getBoolean("send_log", true))
    val logUpload: StateFlow<Boolean> = _logUpload.asStateFlow()

    fun setLogUpload(on: Boolean) {
        testPrefs.edit { putBoolean("send_log", on) }
        _logUpload.value = on
        if (!on) logJob?.cancel()
    }

    /** Sends the log a few seconds after the last thing worth reporting. */
    private fun sendLog() {
        if (!LogUpload.ready || !_logUpload.value) return
        logJob?.cancel()
        logJob = viewModelScope.launch {
            delay(5_000)
            LogUpload.send()
        }
    }

    private val _update = MutableStateFlow<Update>(Update.Idle)
    val update: StateFlow<Update> = _update.asStateFlow()

    init {
        // Only test builds log (to logcat); a release build keeps no record of what is played.
        if (BuildConfig.DEBUG) DebugLog.sink = { Log.i("LivTvee", it) }
        DebugLog.add(
            "livTvee ${BuildConfig.VERSION_NAME} debug, ${Build.MANUFACTURER} ${Build.MODEL}, Android ${Build.VERSION.RELEASE}, " +
                "JioTV ${if (jioAuth.isLoggedIn) "signed in (v${jioAuth.credentials.value.signInV})" else "signed out"}",
        )
        refresh()
        startReminderTicker()
        autoCheckForUpdate()
        if (LogUpload.ready && _logUpload.value) {
            showNotice(
                "This is a test build",
                "It sends the developer a log of the JioTV channels you play and their errors, without your number or sign-in. You can turn that off in Settings.",
                seconds = 15,
            )
        }
        val s = _settings.value
        if (s.resumeLastOnLaunch) s.lastChannelId?.let(::playWhenLoaded)
    }

    // ---- sources -----------------------------------------------------------------------

    fun refresh() {
        loadJio()
        loadSamsung()
        loadIptv()
    }

    // ---- JioTV -------------------------------------------------------------------------

    val jioSignedIn: Boolean get() = jioAuth.isLoggedIn

    private fun loadJio() {
        if (!jioAuth.isLoggedIn) {
            _sources.update { it.copy(jio = emptyList(), loadingJio = false) }
            return
        }
        viewModelScope.launch {
            _sources.update { it.copy(loadingJio = true) }
            jioApi.fetchChannels()
                .onSuccess { list ->
                    DebugLog.add("JioTV list: ${list.size} channels")
                    val refused = _settings.value.jioNotInPlan.toSet()
                    _sources.update { s -> s.copy(jio = list.map { it.copy(notInPlan = it.id in refused) }, loadingJio = false) }
                    // Guides for the first channels; the rest load when a channel is played.
                    list.take(JIO_EPG_PREFETCH).chunked(6).forEach { batch ->
                        batch.map { ch -> async { ch.id to jioApi.fetchEpg(ch.rawId) } }.awaitAll()
                            .let { mergeEpg(it.toMap()) }
                    }
                }
                .onFailure { e ->
                    _sources.update { it.copy(loadingJio = false) }
                    showNotice("JioTV didn't load", e.message ?: "Try again in a moment.")
                }
            checkJioRevoked()
        }
    }

    /** When JioTV has ended the session (signed in elsewhere), say so once and drop its channels. */
    private fun checkJioRevoked() {
        if (jioAuth.takeSessionRevoked()) {
            _sources.update { it.copy(jio = emptyList()) }
            showNotice("Signed out of JioTV", SESSION_ENDED_MSG)
        }
    }

    fun jioPhoneChanged(phone: String) = _jioSignIn.update { it.copy(phone = JioAuth.phoneDigits(phone), message = null) }

    fun jioSendOtp() {
        val phone = _jioSignIn.value.phone
        if (phone.length != 10) {
            _jioSignIn.update { it.copy(message = "Enter the 10-digit Jio mobile number.", ok = false) }
            return
        }
        _jioSignIn.update { it.copy(busy = true, message = null) }
        viewModelScope.launch {
            jioAuth.sendOtp(phone)
                .onSuccess { _jioSignIn.update { it.copy(busy = false, otpSent = true, deviceLimit = false, message = "Code sent by SMS.", ok = true) } }
                .onFailure { e -> _jioSignIn.update { it.copy(busy = false, message = e.message, ok = false) } }
        }
    }

    fun jioVerifyOtp(otp: String) {
        val code = otp.filter(Char::isDigit)
        if (code.length != 6) {
            _jioSignIn.update { it.copy(message = "Enter the 6-digit code from the SMS.", ok = false) }
            return
        }
        _jioSignIn.update { it.copy(busy = true, message = null) }
        viewModelScope.launch {
            jioAuth.verifyOtp(_jioSignIn.value.phone, code)
                .onSuccess { outcome ->
                    when (outcome) {
                        is VerifyOtpOutcome.Success -> jioSignedInDone()
                        VerifyOtpOutcome.DeviceLimit -> _jioSignIn.update {
                            it.copy(busy = false, deviceLimit = true, message = "Too many devices are signed in to this account. Sign out of the others to continue here.", ok = false)
                        }
                    }
                }
                .onFailure { e -> _jioSignIn.update { it.copy(busy = false, message = e.message, ok = false) } }
        }
    }

    fun jioExpireOtherDevices() {
        _jioSignIn.update { it.copy(busy = true, message = null) }
        viewModelScope.launch {
            jioAuth.expireOtherDevicesAndFinish()
                .onSuccess { jioSignedInDone() }
                .onFailure { e -> _jioSignIn.update { it.copy(busy = false, message = e.message, ok = false) } }
        }
    }

    fun jioChangeNumber() = _jioSignIn.update { JioSignIn(phone = it.phone) }

    private fun jioSignedInDone() {
        _jioSignIn.value = JioSignIn()
        updateSettings { it.copy(jioNotInPlan = emptyList()) } // another number, another plan
        showNotice("Signed in to JioTV", "Loading your channels…")
        loadJio()
    }

    fun jioSignOut() {
        viewModelScope.launch {
            jioAuth.logout()
            jioTokens.clear()
            _sources.update { it.copy(jio = emptyList()) }
            _jioSignIn.value = JioSignIn()
            showNotice("Signed out of JioTV", "")
        }
    }

    /** The ways to start a JioTV channel, in the order they are tried. */
    private enum class JioWay(val label: String) {
        Sdk("player SDK"),
        Official("JioTV app"),

        /** The request this app always sent, which mobile plans play with. */
        Mobile("mobile"),
    }

    /**
     * Tries each [JioWay] until the channel plays. A stream that stops later is asked for again,
     * up to twice, as the JioTV player does. When every way fails the first one's error is shown (debug
     * builds list them all).
     */
    private fun playJio(channel: Channel, quality: Quality) {
        player.showTuning()
        playJob = viewModelScope.launch {
            val errors = ArrayList<Pair<JioWay, String>>()
            for (way in JioWay.entries) {
                var restarts = 0
                while (true) {
                    val error = startJio(way, channel, quality)
                    if (_current.value?.id != channel.id) return@launch
                    DebugLog.add("JioTV ${channel.rawId} ${channel.name} (${if (channel.requiresSubscription) "premium" else "free or Jio"}), ${way.label} way: ${error ?: "plays"}")
                    if (error != null) {
                        errors += way to error
                        break
                    }
                    markNotInPlan(channel, false)
                    sendLog()
                    if (_epg.value[channel.id].isNullOrEmpty()) mergeEpg(mapOf(channel.id to jioApi.fetchEpg(channel.rawId)))
                    val since = SystemClock.elapsedRealtime()
                    val stopped = player.state.first { it.status == PlayerHost.Status.Error }
                    if (SystemClock.elapsedRealtime() - since > 60_000) restarts = 0
                    if (restarts++ == 2) {
                        sendLog()
                        player.showError(stopped.error ?: NOT_PLAYING)
                        return@launch
                    }
                    player.showTuning()
                }
                if (!jioAuth.isLoggedIn) break // the session ended: another way can't help
                player.showTuning()
            }
            sendLog()
            checkJioRevoked()
            val all = if (BuildConfig.DEBUG) errors.joinToString("") { (w, e) -> "\n${w.label}: $e" } else ""
            val refused = isNotInPlan(errors.map { it.second })
            markNotInPlan(channel, refused)
            player.showError((if (refused) NOT_IN_PLAN_MSG else errors.firstOrNull()?.second ?: NOT_PLAYING) + all)
        }
    }

    /** Remembers (and labels) whether the signed-in plan includes [channel]. */
    private fun markNotInPlan(channel: Channel, refused: Boolean) {
        if ((channel.id in _settings.value.jioNotInPlan) == refused) return
        updateSettings { s -> s.copy(jioNotInPlan = if (refused) s.jioNotInPlan + channel.id else s.jioNotInPlan - channel.id) }
        _sources.update { s -> s.copy(jio = s.jio.map { if (it.id == channel.id) it.copy(notInPlan = refused) else it }) }
    }

    /** Null once [channel] plays this [way], else the error to show. */
    private suspend fun startJio(way: JioWay, channel: Channel, quality: Quality): String? {
        if (way == JioWay.Mobile) return startJioMobile(channel, quality)
        val play = jioSdk.liveUrl(channel.rawId, official = way == JioWay.Official).getOrElse { return it.message ?: NOT_PLAYING }
        if (_current.value?.id != channel.id) return null
        player.playJioSdk(
            channel,
            play.url,
            play.dash,
            play.license,
            jioSdk.streamHeaders(channel.rawId, play),
            jioSdk.userAgent,
            JioConst.languageCode(channel.languageId),
            quality,
        )
        return awaitStart()
    }

    /** Null when the stream just started plays (or is still loading after 30 s), else the player's error. */
    private suspend fun awaitStart(): String? {
        val s = withTimeoutOrNull(30_000) {
            player.state.first { it.status == PlayerHost.Status.Playing || it.status == PlayerHost.Status.Error }
        }
        return if (s?.status == PlayerHost.Status.Error) s.error ?: NOT_PLAYING else null
    }

    /** The mobile-plan way, as it always was; null once the stream plays, else the error to show. */
    private suspend fun startJioMobile(channel: Channel, quality: Quality): String? {
        val live = jioApi.getLiveUrl(channel.rawId).getOrElse { e ->
            return e.message ?: NOT_PLAYING
        }
        if (_current.value?.id != channel.id) return null
        live.hdnea.takeIf { it.isNotEmpty() }?.let { jioTokens.set(channel.rawId, it) }
        val dash = live.wantsDash(quality)
        val url = if (dash) live.selectBestMpd(quality) else live.selectBestHls(quality)
        if (url.isEmpty()) {
            return "JioTV didn't send a stream for this channel."
        }
        val interceptor = JioInterceptor({ jioAuth.credentials.value }, channel.rawId, url, dash, jioTokens)
        val drm = if (dash && live.licenseUrl.isNotEmpty()) {
            JioDrmCallback(
                jioApi,
                live.licenseUrl,
                url,
                channel.rawId,
                { jioTokens.effective(channel.rawId, url) },
                OkHttpDataSource.Factory(Http.client),
            )
        } else {
            null
        }
        player.playJio(channel, url, dash, interceptor, drm, quality)
        return awaitStart()
    }

    /** Countries the free channels load for; by default the TV's own. */
    fun iptvCountries(s: AppSettings = _settings.value): List<String> =
        s.iptvCountries ?: listOfNotNull(homeCountry.takeIf { it.length == 2 })

    /** Every Samsung TV+ channel in every region, as loaded; [Sources.samsung] is the chosen regions' part. */
    private var samsungFull: List<Channel> = emptyList()

    /** The Samsung TV+ channels of the chosen regions, this TV's own first, each listed once. */
    private fun samsungShown(): List<Channel> =
        samsungInRegions(samsungFull, _settings.value.samsungRegions, homeCountry)

    /** How many Samsung TV+ channels each region has (upper-case codes), across every region. */
    fun samsungRegionCounts(): Map<String, Int> = samsungFull.groupingBy { it.regionOrLang.uppercase() }.eachCount()

    private fun loadSamsung() = viewModelScope.launch {
        _sources.update { it.copy(loadingSamsung = true) }
        try {
            val cat = Samsung.fetchChannels()
            samsungFull = cat.channels
            _sources.update {
                it.copy(samsung = samsungShown(), samsungHeaders = cat.headers, samsungRegions = cat.regions, loadingSamsung = false)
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
            Page.JioTv -> Genres.inLanguages(s.jio, _settings.value.languages)
            Page.Samsung -> s.samsung
            Page.Iptv -> Genres.inLanguages(s.iptv, _settings.value.languages)
            Page.Hd -> Genres.inLanguages(s.all, _settings.value.languages).filter { it.isHd }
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
        if (channel.provider == Provider.JioTv) {
            playJio(channel, quality)
        } else if (channel.provider == Provider.SamsungTvPlus) {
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
            val ch = sources.first { s -> s.all.any { it.id == channelId } || (!s.loadingSamsung && !s.loadingIptv && !s.loadingJio) }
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
            Provider.JioTv -> _sources.value.jio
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
            Page.JioTv -> Provider.JioTv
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

    // ---- updates -----------------------------------------------------------------------

    /** A quiet check a little after start, at most every [UPDATE_CHECK_EVERY_MS]. */
    private fun autoCheckForUpdate() {
        val s = _settings.value
        if (!s.updateChecks || System.currentTimeMillis() - s.lastUpdateCheckMs < UPDATE_CHECK_EVERY_MS) return
        viewModelScope.launch {
            delay(UPDATE_CHECK_DELAY_MS)
            checkForUpdate(manual = false)
        }
    }

    /** Asks GitHub for the latest release. [manual] checks also say when nothing is new. */
    fun checkForUpdate(manual: Boolean = true) {
        if (_update.value is Update.Checking || _update.value is Update.Downloading) return
        _update.value = Update.Checking
        viewModelScope.launch {
            val result = runCatching { Updates.check(BuildConfig.VERSION_NAME) }
            updateSettings { it.copy(lastUpdateCheckMs = System.currentTimeMillis()) }
            result.onSuccess { info ->
                if (info == null) {
                    _update.value = Update.UpToDate
                    if (manual) showNotice("livTvee is up to date", "You have the newest version, ${BuildConfig.VERSION_NAME}.")
                } else {
                    _update.value = Update.Available(info)
                    showNotice(
                        "livTvee ${info.version} is available",
                        "You have ${BuildConfig.VERSION_NAME}. Update to get the newest features and fixes.",
                        "Update",
                        ::installUpdate,
                        seconds = 20,
                    )
                }
            }.onFailure { e ->
                _update.value = Update.Failed("Couldn't check for updates. ${Http.describe(e)}")
                if (manual) showNotice("Couldn't check for updates", Http.describe(e))
            }
        }
    }

    /** Downloads the available update and opens Android's installer. */
    fun installUpdate() {
        val info = when (val u = _update.value) {
            is Update.Available -> u.info
            else -> return
        }
        val ctx = getApplication<Application>()
        _update.value = Update.Downloading(info, 0f)
        showNotice("Downloading livTvee ${info.version}", "The installer opens when the download is done.", seconds = 6)
        viewModelScope.launch {
            runCatching { Updates.download(info, ctx.cacheDir) { p -> _update.value = Update.Downloading(info, p) } }
                .onSuccess { apk ->
                    _update.value = Update.Available(info)
                    when (Updates.install(ctx, apk)) {
                        Updates.InstallStart.Opened -> Unit
                        Updates.InstallStart.NeedsPermission -> showNotice(
                            "Allow livTvee to install updates",
                            "Turn on the permission, come back and choose Update again.",
                            seconds = 12,
                        )
                        Updates.InstallStart.Unsupported -> showNotice(
                            "This TV can't install from livTvee",
                            "Download the new version from the livTvee releases page on GitHub instead.",
                            seconds = 12,
                        )
                    }
                }
                .onFailure { e ->
                    _update.value = Update.Available(info)
                    showNotice("The update didn't download", e.message?.takeIf { e is java.io.IOException && it.startsWith("The ") } ?: Http.describe(e))
                }
        }
    }

    fun setUpdateChecks(on: Boolean) = updateSettings { it.copy(updateChecks = on) }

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

private const val JIO_EPG_PREFETCH = 36
/** [localeCountry] upper-cased, except that an Indian time zone means India. */
internal fun homeCountryOf(localeCountry: String, timeZoneId: String): String =
    if (timeZoneId == "Asia/Kolkata" || timeZoneId == "Asia/Calcutta") "IN" else localeCountry.uppercase()

/** The [AppSettings.samsungRegions] entry meaning every region. */
const val ALL_REGIONS = "all"

/**
 * The channels of [regions] (upper-case codes; [ALL_REGIONS] or none: every region), those of
 * [home] first. A channel listed in several regions is kept once.
 */
internal fun samsungInRegions(channels: List<Channel>, regions: List<String>, home: String): List<Channel> {
    val wanted = regions.map { it.uppercase() }.toSet()
    val all = wanted.isEmpty() || ALL_REGIONS.uppercase() in wanted
    val picked = if (all) channels else channels.filter { it.regionOrLang.uppercase() in wanted }
    val seen = HashSet<String>()
    return (picked.filter { it.regionOrLang == home } + picked).filter { seen.add(it.id) }
}

private const val NOT_PLAYING = "This channel isn't playing right now."

/** Shown when JioTV turned the channel down for the plan every way it was asked. */
internal const val NOT_IN_PLAN_MSG = "Not in your plan: JioTV says the plan on the number you signed in with doesn't include this channel. " +
    "The JioTV+ app on a JioFiber or AirFiber box signs in with that connection's own plan, which livTvee can't use yet."

/** True when every way failed only because JioTV said the plan doesn't include the channel. */
internal fun isNotInPlan(errors: List<String>): Boolean =
    errors.isNotEmpty() && errors.all { it.startsWith(SUBSCRIPTION_REQUIRED_MSG) }
private const val UPDATE_CHECK_EVERY_MS = 6 * 60 * 60 * 1000L
private const val UPDATE_CHECK_DELAY_MS = 10_000L

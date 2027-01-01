package dev.livtvee.tv.playback

import android.app.ActivityManager
import android.content.Context
import androidx.annotation.OptIn
import androidx.media3.common.C
import androidx.media3.common.Format
import androidx.media3.common.MediaItem
import androidx.media3.common.MimeTypes
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.TrackSelectionOverride
import androidx.media3.common.Tracks
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.DefaultHttpDataSource
import androidx.media3.datasource.okhttp.OkHttpDataSource
import androidx.media3.datasource.HttpDataSource
import androidx.media3.exoplayer.DefaultLoadControl
import androidx.media3.exoplayer.DefaultRenderersFactory
import androidx.media3.exoplayer.dash.DashMediaSource
import androidx.media3.exoplayer.hls.HlsMediaSource
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.upstream.DefaultBandwidthMeter
import androidx.media3.exoplayer.drm.DefaultDrmSessionManager
import androidx.media3.exoplayer.drm.DefaultDrmSessionManagerProvider
import androidx.media3.exoplayer.drm.FrameworkMediaDrm
import androidx.media3.exoplayer.drm.MediaDrmCallback
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import dev.livtvee.tv.core.Channel
import dev.livtvee.tv.core.DebugLog
import dev.livtvee.tv.core.Http
import dev.livtvee.tv.core.Provider
import dev.livtvee.tv.core.Quality
import kotlinx.coroutines.flow.MutableStateFlow
import okhttp3.Interceptor
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import java.net.CookieHandler
import java.net.CookieManager

/**
 * Owns the one ExoPlayer. Media3 does what the desktop app's local proxy does: request headers
 * per channel, quality choice and the Widevine licence request, so no proxy runs on the TV.
 */
@OptIn(UnstableApi::class)
class PlayerHost(context: Context) {
    enum class Status { Idle, Buffering, Playing, Error }

    /** One audio track: [label] is the language or the stream's own name, [detail] the format. */
    data class AudioTrack(val index: Int, val label: String, val detail: String, val selected: Boolean)

    data class State(
        val status: Status = Status.Idle,
        val error: String? = null,
        val audioTracks: List<AudioTrack> = emptyList(),
        val videoHeight: Int = 0,
        /** The stream carries captions (CEA-608/708 or a subtitle track). */
        val hasCaptions: Boolean = false,
        val captionsOn: Boolean = false,
    )

    /** Only JioTV errors go to the debug log: a playlist's stream addresses can hold its password. */
    private var isJio = false

    /** The channel playing, so an error can say what it means for that source. */
    private var channel: Channel? = null

    private val _state = MutableStateFlow(State())
    val state: StateFlow<State> = _state.asStateFlow()

    // Decoder fallback and a short start-up buffer, as the JioTV player uses. The buffer is also
    // capped in bytes: Media3's default allows ~130 MB of video, more than a low-memory TV's whole
    // app heap (a TCL set with a 128 MB limit ran out of memory on an HD Widevine channel).
    val player: ExoPlayer = ExoPlayer.Builder(context, DefaultRenderersFactory(context).setEnableDecoderFallback(true))
        .setLoadControl(
            DefaultLoadControl.Builder()
                .setBufferDurationsMs(15_000, 50_000, 1_000, 2_000)
                .setTargetBufferBytes(bufferBytes(context))
                .setPrioritizeTimeOverSizeThresholds(false)
                .build(),
        )
        // Assume a fast connection at first, so Auto opens on the best variant (as the desktop
        // does) instead of climbing up from a low one; it adapts to the real speed after that.
        .setBandwidthMeter(DefaultBandwidthMeter.Builder(context).setInitialBitrateEstimate(INITIAL_BITRATE).build())
        .build().apply {
        playWhenReady = true
        // Captions start off, as on the desktop; the HUD button turns them on.
        trackSelectionParameters = trackSelectionParameters.buildUpon().setTrackTypeDisabled(C.TRACK_TYPE_TEXT, true).build()
        addListener(object : Player.Listener {
            override fun onPlaybackStateChanged(playbackState: Int) = publish()
            override fun onIsPlayingChanged(isPlaying: Boolean) = publish()
            override fun onTracksChanged(tracks: Tracks) = publish()
            override fun onVideoSizeChanged(videoSize: androidx.media3.common.VideoSize) = publish()
            override fun onPlayerError(error: PlaybackException) {
                if (isJio) DebugLog.add("player ${error.errorCodeName}${details(error)}")
                if (error.errorCode == PlaybackException.ERROR_CODE_BEHIND_LIVE_WINDOW) {
                    // Fell behind the live edge (slow network): jump back to live.
                    seekToDefaultPosition()
                    prepare()
                    return
                }
                _state.value = _state.value.copy(status = Status.Error, error = describe(error, channel))
            }
        })
    }

    private fun publish() {
        val p = player
        val status = when {
            _state.value.status == Status.Error && p.playbackState == Player.STATE_IDLE -> Status.Error
            p.playbackState == Player.STATE_IDLE -> Status.Idle
            p.playbackState == Player.STATE_BUFFERING -> Status.Buffering
            p.playbackState == Player.STATE_READY || p.isPlaying -> Status.Playing
            else -> Status.Idle
        }
        _state.value = _state.value.copy(
            status = status,
            error = if (status == Status.Error) _state.value.error else null,
            hasCaptions = p.currentTracks.groups.any { it.type == C.TRACK_TYPE_TEXT },
            captionsOn = C.TRACK_TYPE_TEXT !in p.trackSelectionParameters.disabledTrackTypes,
            audioTracks = audioTracks(),
            videoHeight = p.videoSize.height,
        )
    }

    /** Starts [channel]. [extraHeaders] are provider headers (Samsung's catalogue headers). */
    fun play(channel: Channel, quality: Quality, extraHeaders: Map<String, String> = emptyMap(), resolvedUrl: String? = null) {
        isJio = false
        this.channel = channel
        val headers = LinkedHashMap<String, String>()
        headers.putAll(extraHeaders)
        channel.httpHeaders.forEach { headers[it.name] = it.value }
        val dataSource = OkHttpDataSource.Factory(Http.client).setDefaultRequestProperties(headers)
        val drm = DefaultDrmSessionManagerProvider().apply { setDrmHttpDataSourceFactory(dataSource) }
        val factory = DefaultMediaSourceFactory(dataSource).setDrmSessionManagerProvider(drm)

        val item = MediaItem.Builder()
            .setUri(resolvedUrl ?: channel.streamUrl)
            .setMediaId(channel.id)
            .apply {
                mimeTypeFor(channel, resolvedUrl)?.let(::setMimeType)
                channel.licenseUrl?.let { lic ->
                    setDrmConfiguration(
                        MediaItem.DrmConfiguration.Builder(C.WIDEVINE_UUID)
                            .setLicenseUri(lic)
                            .setLicenseRequestHeaders(headers)
                            .build(),
                    )
                }
            }
            .build()

        _state.value = State(status = Status.Buffering)
        player.stop()
        applyQuality(quality)
        preferAudio(null)
        player.setMediaSource(factory.createMediaSource(item))
        player.prepare()
        player.play()
    }

    /**
     * Starts a JioTV stream: [interceptor] adds the channel's headers and token to every request,
     * and [drm] fetches licences for protected (DASH) channels.
     */
    fun playJio(channel: Channel, url: String, dash: Boolean, interceptor: Interceptor, drm: MediaDrmCallback?, quality: Quality) {
        isJio = true
        this.channel = channel
        val client = Http.client.newBuilder().addInterceptor(interceptor).build()
        val dataSource = OkHttpDataSource.Factory(client)
        val factory = DefaultMediaSourceFactory(dataSource)
        if (drm != null) {
            val manager = DefaultDrmSessionManager.Builder()
                .setUuidAndExoMediaDrmProvider(C.WIDEVINE_UUID, FrameworkMediaDrm.DEFAULT_PROVIDER)
                .build(drm)
            factory.setDrmSessionManagerProvider { manager }
        }
        val item = MediaItem.Builder()
            .setUri(url)
            .setMediaId(channel.id)
            .setMimeType(if (dash) MimeTypes.APPLICATION_MPD else MimeTypes.APPLICATION_M3U8)
            .apply { if (drm != null) setDrmConfiguration(MediaItem.DrmConfiguration.Builder(C.WIDEVINE_UUID).build()) }
            .build()
        _state.value = State(status = Status.Buffering)
        player.stop()
        applyQuality(quality)
        preferAudio(null)
        player.setMediaSource(factory.createMediaSource(item))
        player.prepare()
        player.play()
    }

    /**
     * Starts a JioTV stream the way the player SDK does (see `JioSdk`): the system
     * HTTP stack with [headers] on every manifest, segment and licence request, a cookie manager
     * that replays the CDN's cookies, and the Widevine licence asked from [license] directly.
     */
    fun playJioSdk(
        channel: Channel,
        url: String,
        dash: Boolean,
        license: String,
        headers: Map<String, String>,
        userAgent: String,
        language: String?,
        quality: Quality,
    ) {
        isJio = true
        this.channel = channel
        if (CookieHandler.getDefault() == null) CookieHandler.setDefault(CookieManager())
        val ds = DefaultHttpDataSource.Factory()
            .setUserAgent(userAgent)
            .setAllowCrossProtocolRedirects(true)
            .setDefaultRequestProperties(headers)
        val source = if (dash) {
            DashMediaSource.Factory(ds).createMediaSource(
                MediaItem.Builder().setUri(url).setMediaId(channel.id).setMimeType(MimeTypes.APPLICATION_MPD)
                    .apply {
                        if (license.isNotEmpty()) {
                            setDrmConfiguration(
                                MediaItem.DrmConfiguration.Builder(C.WIDEVINE_UUID).setLicenseUri(license)
                                    .setMultiSession(true).setLicenseRequestHeaders(headers).build(),
                            )
                        }
                    }.build(),
            )
        } else {
            HlsMediaSource.Factory(ds).setPlaylistParserFactory(NoIFramePlaylistParserFactory())
                .setAllowChunklessPreparation(true)
                .createMediaSource(MediaItem.Builder().setUri(url).setMediaId(channel.id).build())
        }
        _state.value = State(status = Status.Buffering)
        player.stop()
        applyQuality(quality)
        preferAudio(language)
        player.setMediaSource(source)
        player.prepare()
        player.play()
    }

    /** Prefers the channel's own audio language when a stream carries several; null: no preference. */
    private fun preferAudio(language: String?) {
        player.trackSelectionParameters = player.trackSelectionParameters.buildUpon()
            .setPreferredAudioLanguages(*listOfNotNull(language).toTypedArray())
            .build()
    }

    /** Shows [message] in the player, for a stream that couldn't be started at all. */
    fun showError(message: String) {
        player.stop()
        _state.value = State(status = Status.Error, error = message)
    }

    /** Shows the tuning state while the stream URL is being resolved. */
    fun showTuning() {
        player.stop()
        _state.value = State(status = Status.Buffering)
    }

    fun retry() {
        _state.value = _state.value.copy(status = Status.Buffering, error = null)
        player.prepare()
        player.play()
    }

    fun stop() {
        player.stop()
        player.clearMediaItems()
        _state.value = State()
    }

    fun release() = player.release()

    /**
     * The desktop's quality rules. High pins the best variant; Auto starts there (see the
     * bandwidth estimate above) and steps down only when the connection can't keep up.
     * Media3 would otherwise never pick a variant larger than the screen, so a 720p TV (or the
     * emulator) never got 1080p: that limit is off, as on the desktop.
     */
    fun applyQuality(quality: Quality) {
        val b = player.trackSelectionParameters.buildUpon()
            .clearVideoSizeConstraints()
            .clearViewportSizeConstraints()
            .setForceHighestSupportedBitrate(false)
            .setForceLowestBitrate(false)
        when (quality) {
            Quality.Auto -> {}
            Quality.High -> b.setForceHighestSupportedBitrate(true)
            Quality.Medium -> b.setMaxVideoSize(1280, 720)
            Quality.Low -> b.setForceLowestBitrate(true)
        }
        player.trackSelectionParameters = b.build()
    }

    private fun audioGroups() = player.currentTracks.groups.filter { it.type == C.TRACK_TYPE_AUDIO && it.isSupported }

    /**
     * The audio choices, one per language and format. DASH streams (JioTV, Sony) often list the
     * same commentary at two or three bitrates as separate tracks; those merge into one entry,
     * which plays the best of them. [AudioTrack.index] is that track's place in [audioGroups].
     */
    private fun audioTracks(): List<AudioTrack> {
        val groups = audioGroups()
        val choices = groups.mapIndexed { i, g -> Triple(i, g, describe(g.getTrackFormat(0), i)) }
        return choices.groupBy { it.third }.values.map { same ->
            val best = same.maxBy { (_, g, _) -> g.getTrackFormat(0).bitrate }
            val (label, detail) = best.third
            AudioTrack(best.first, label, detail, same.any { (_, g, _) -> g.isSelected })
        }
    }

    /** A track's name ("Hindi", the stream's own label) and format ("Stereo · AAC"). */
    private fun describe(f: Format, i: Int): Pair<String, String> {
        val lang = f.language?.let { java.util.Locale.forLanguageTag(it).displayLanguage }?.takeIf { it.isNotBlank() && it != "und" }
        // Streams often name tracks with a bare code ("hin"); show the language instead.
        val label = f.label?.takeIf { it.isNotBlank() && it.length > 3 } ?: lang ?: f.label ?: "Track ${i + 1}"
        val channels = when (f.channelCount) {
            1 -> "Mono"
            2 -> "Stereo"
            6 -> "5.1"
            8 -> "7.1"
            Format.NO_VALUE -> null
            else -> "${f.channelCount} channels"
        }
        val codec = when (f.sampleMimeType) {
            MimeTypes.AUDIO_AC3 -> "Dolby Digital"
            MimeTypes.AUDIO_E_AC3, MimeTypes.AUDIO_E_AC3_JOC -> "Dolby Digital Plus"
            MimeTypes.AUDIO_AAC -> "AAC"
            else -> null
        }
        return label to listOfNotNull(channels, codec).joinToString(" · ")
    }

    fun setCaptions(on: Boolean) {
        player.trackSelectionParameters = player.trackSelectionParameters.buildUpon()
            .setTrackTypeDisabled(C.TRACK_TYPE_TEXT, !on)
            .build()
        publish()
    }

    fun selectAudio(index: Int) {
        val g = audioGroups().getOrNull(index) ?: return
        player.trackSelectionParameters = player.trackSelectionParameters.buildUpon()
            .setOverrideForType(TrackSelectionOverride(g.mediaTrackGroup, 0))
            .build()
    }

    companion object {
        private const val INITIAL_BITRATE = 25_000_000L

        /** A quarter of the app's heap for buffered media, between 16 and 64 MB. */
        fun bufferBytes(context: Context): Int {
            val heapMb = (context.getSystemService(Context.ACTIVITY_SERVICE) as ActivityManager).memoryClass
            return bufferBytesFor(heapMb)
        }

        fun bufferBytesFor(heapMb: Int): Int = (heapMb / 4).coerceIn(16, 64) * 1024 * 1024

        /** The desktop app's routing (`play_channel` in ui.rs), as MIME hints for Media3. */
        fun mimeTypeFor(ch: Channel, resolvedUrl: String? = null): String? {
            val path = (resolvedUrl ?: ch.streamUrl).substringBefore('?').lowercase()
            val last = path.substringAfterLast('/')
            return when {
                path.endsWith(".mpd") -> MimeTypes.APPLICATION_MPD
                // Samsung streams are HLS unless the redirect lands on a DASH manifest.
                ch.provider == Provider.SamsungTvPlus -> MimeTypes.APPLICATION_M3U8
                last.endsWith(".m3u8") || last.endsWith(".m3u") -> MimeTypes.APPLICATION_M3U8
                // An extension-less URL (or a .php playlist) is nearly always HLS.
                ch.streamUrl.startsWith("http") && ('.' !in last || last.endsWith(".php")) -> MimeTypes.APPLICATION_M3U8
                else -> null // MPEG-TS, MP4…: let Media3 detect it.
            }
        }

        /** The causes of [e] and the address that failed, for the debug log. */
        private fun details(e: PlaybackException): String =
            generateSequence(e.cause) { it.cause }.take(5).joinToString("") { c ->
                val http = c as? HttpDataSource.InvalidResponseCodeException
                " <- ${c.javaClass.simpleName}: " +
                    (http?.let { "${it.responseCode} ${it.dataSpec.uri}" } ?: c.message.orEmpty().take(160))
            }

        /** " (error 403)" when a server's refusal caused [e], else nothing. */
        private fun httpStatus(e: PlaybackException): String =
            generateSequence<Throwable>(e) { it.cause }.take(8)
                .firstNotNullOfOrNull { (it as? HttpDataSource.InvalidResponseCodeException)?.responseCode }
                ?.let { " (error $it)" }.orEmpty()

        /**
         * What to show for [e] on [ch]. Samsung TV+ refuses its protected channels (403) outside the
         * country they are for, so that is said plainly instead of blaming the TV.
         */
        fun describe(e: PlaybackException, ch: Channel? = null): String {
            val status = generateSequence<Throwable>(e) { it.cause }.take(8)
                .firstNotNullOfOrNull { (it as? HttpDataSource.InvalidResponseCodeException)?.responseCode }
            if (ch?.provider == Provider.SamsungTvPlus && (status == 403 || status == 451)) {
                return "Geo-restricted: this channel can only be watched in its own region."
            }
            return describeCode(e)
        }

        private fun describeCode(e: PlaybackException): String = when (e.errorCode) {
            PlaybackException.ERROR_CODE_IO_NETWORK_CONNECTION_FAILED,
            PlaybackException.ERROR_CODE_IO_NETWORK_CONNECTION_TIMEOUT,
            -> "The stream can't be reached. Check the internet connection."
            PlaybackException.ERROR_CODE_IO_BAD_HTTP_STATUS -> "The channel's server refused the stream${httpStatus(e)}."
            PlaybackException.ERROR_CODE_IO_FILE_NOT_FOUND -> "This channel is off the air right now."
            PlaybackException.ERROR_CODE_DRM_LICENSE_ACQUISITION_FAILED,
            PlaybackException.ERROR_CODE_DRM_PROVISIONING_FAILED,
            PlaybackException.ERROR_CODE_DRM_DISALLOWED_OPERATION,
            -> "This protected channel can't play on this device${httpStatus(e)}."
            PlaybackException.ERROR_CODE_DECODING_FORMAT_UNSUPPORTED,
            PlaybackException.ERROR_CODE_DECODER_INIT_FAILED,
            -> "This TV can't decode this channel's video."
            PlaybackException.ERROR_CODE_PARSING_CONTAINER_MALFORMED,
            PlaybackException.ERROR_CODE_PARSING_MANIFEST_MALFORMED,
            -> "The channel sent a broken stream."
            else -> "This channel isn't playing right now."
        }
    }
}

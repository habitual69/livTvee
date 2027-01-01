package dev.livtvee.tv.core

import kotlinx.serialization.Serializable

/** Ported from the desktop app's `src/models.rs`. */
@Serializable
enum class Provider(val label: String) {
    SamsungTvPlus("Samsung TV+"),
    JioTv("JioTV"),

    /** Free channels from iptv-org and the user's own M3U playlists. */
    Iptv("Free IPTV"),
}

@Serializable
enum class Quality(val key: String, val label: String) {
    Auto("auto", "Auto"),
    High("high", "High"),
    Medium("medium", "Medium"),
    Low("low", "Low"),
}

@Serializable
data class Header(val name: String, val value: String)

@Serializable
data class Channel(
    val id: String,
    val rawId: String,
    val provider: Provider,
    val name: String,
    val description: String = "",
    val logoUrl: String = "",
    val group: String = "",
    val regionOrLang: String = "",
    val categoryId: Int = 0,
    val languageId: Int = 0,
    val channelNo: Int? = null,
    val isHd: Boolean = false,
    val isDrm: Boolean = false,
    val streamUrl: String = "",
    val licenseUrl: String? = null,
    val requiresSubscription: Boolean = false,
    /** JioTV refused this channel for the signed-in plan the last time it was played. */
    val notInPlan: Boolean = false,
    val isCatchupAvailable: Boolean = false,
    /** Spoken languages (names such as "Hindi"), where the source says; JioTV uses [regionOrLang]. */
    val languages: List<String> = emptyList(),
    /** Extra request headers the stream needs (Referer, User-Agent). */
    val httpHeaders: List<Header> = emptyList(),
)

@Serializable
data class EpgProgram(
    val srno: Long? = null,
    val channelId: String,
    val title: String,
    val description: String = "",
    val showtime: String = "",
    val startMs: Long,
    val endMs: Long,
    val isCatchupAvailable: Boolean = false,
) {
    fun isLiveAt(nowMs: Long): Boolean = nowMs in startMs..endMs

    fun progressAt(nowMs: Long): Float {
        val total = (endMs - startMs).coerceAtLeast(1).toDouble()
        val elapsed = (nowMs - startMs).coerceIn(0, (endMs - startMs).coerceAtLeast(0)).toDouble()
        return (elapsed / total).toFloat()
    }
}

/** A user-supplied M3U playlist, with an optional XMLTV guide. */
@Serializable
data class CustomPlaylist(
    val name: String,
    val m3uUrl: String,
    val epgUrl: String? = null,
    val enabled: Boolean = true,
)

/** A programme the user asked to be reminded about. */
@Serializable
data class Reminder(
    val channelId: String,
    val channelName: String,
    val title: String,
    val startMs: Long,
)

/**
 * Saved settings. Every field has a default, so older files keep loading when fields are added
 * (the same rule as the desktop app's `#[serde(default)]`).
 */
@Serializable
data class AppSettings(
    val favorites: List<String> = emptyList(),
    val recent: List<String> = emptyList(),
    val samsungRegions: List<String> = listOf("all"),
    val preferredQuality: Quality = Quality.Auto,
    val lastChannelId: String? = null,
    val resumeLastOnLaunch: Boolean = false,
    /** On by default on TV, where free channels are the main draw before any sign-in. */
    val iptvEnabled: Boolean = true,
    /** iptv-org country codes (upper case). Empty = every country. */
    val iptvCountries: List<String>? = null,
    val iptvHideNsfw: Boolean = true,
    val iptvGuideAuto: Boolean = true,
    val iptvGuideUrls: List<String> = emptyList(),
    val customPlaylists: List<CustomPlaylist> = emptyList(),
    val reminders: List<Reminder> = emptyList(),
    /** Look for a newer release on GitHub when the app starts. */
    val updateChecks: Boolean = true,
    /** When the last automatic update check ran (epoch ms). */
    val lastUpdateCheckMs: Long = 0,
    /** JioTV channel ids the signed-in plan doesn't include (learnt on playing; cleared on sign-in). */
    val jioNotInPlan: List<String> = emptyList(),
    /** The first-run questions (languages, then genres) have been answered or skipped. */
    val prefsDone: Boolean = false,
    /** JioTV languages to list (names, as in `Channel.regionOrLang`). Empty = every language. */
    val languages: List<String> = emptyList(),
    /** Favourite genres ([Genres.all] names), most important first: Home shows their rows first. */
    val genres: List<String> = emptyList(),
) {
    companion object {
        const val MAX_RECENT = 24
    }
}

@Serializable
data class JioCredentials(
    val ssoToken: String = "",
    val uniqueId: String = "",
    val crm: String = "",
    val uid: String = "",
    val accessToken: String = "",
    val refreshToken: String = "",
    val lbCookie: String = "",
    val deviceId: String = "",
    val lastTokenRefreshTs: Long = 0,
    val lastSsoRefreshTs: Long = 0,
    /** Which JioTV sign-in gave these tokens: 2 is the JioTV app's own, less is the older one. */
    val signInV: Int = 0,
) {
    val isLoggedIn: Boolean
        get() = accessToken.isNotEmpty() && ssoToken.isNotEmpty() && crm.isNotEmpty()
}

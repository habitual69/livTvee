package dev.livtvee.tv.core

/**
 * One set of genres across every source, for the Home rows and the genre preference. JioTV,
 * Samsung TV+ and iptv-org each name their categories differently; [of] maps them onto this set.
 */
object Genres {
    val all: List<String> = listOf(
        "Entertainment",
        "Movies",
        "News",
        "Sports",
        "Kids",
        "Music",
        "Devotional",
        "Infotainment",
        "Lifestyle",
        "Business",
        "Education",
    )

    /** The genre a source's category name belongs to; null when it fits none. */
    fun of(group: String): String? {
        val g = group.lowercase()
        fun has(vararg words: String) = words.any { it in g }
        return when {
            has("kid", "children", "cartoon", "animation") -> "Kids"
            has("movie", "film", "cinema") -> "Movies"
            has("news") -> "News"
            has("sport") -> "Sports"
            has("music") -> "Music"
            has("devotion", "religio", "spiritual", "darshan") -> "Devotional"
            has("business", "financ", "econom") -> "Business"
            has("educat", "learn") -> "Education"
            has("infotain", "documentar", "science", "nature", "history", "culture") -> "Infotainment"
            has("lifestyle", "cook", "food", "travel", "outdoor", "shop", "auto") -> "Lifestyle"
            has("entertain", "general", "comedy", "series", "drama", "reality", "classic", "family") -> "Entertainment"
            else -> null
        }
    }

    /** Every genre, the chosen ones first and in the order they were picked. */
    fun ordered(chosen: List<String>): List<String> = chosen.filter { it in all } + all.filter { it !in chosen }

    /**
     * The channels in the chosen languages; every channel when none is chosen. JioTV channels are
     * matched by their language, free channels by the languages iptv-org lists for them (those
     * without any are left out, unless that would leave no free channel at all). Other sources
     * carry no language, so they all stay.
     */
    fun inLanguages(channels: List<Channel>, languages: List<String>): List<Channel> {
        if (languages.isEmpty()) return channels
        val wanted = languages.toSet()
        val anyFree = channels.any { it.provider == Provider.Iptv && it.languages.any(wanted::contains) }
        return channels.filter {
            when (it.provider) {
                Provider.JioTv -> it.regionOrLang in wanted
                Provider.Iptv -> !anyFree || it.languages.any(wanted::contains)
                else -> true
            }
        }
    }
}

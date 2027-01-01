package dev.livtvee.tv.playback

import android.net.Uri
import androidx.annotation.OptIn
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.hls.playlist.HlsMediaPlaylist
import androidx.media3.exoplayer.hls.playlist.HlsMultivariantPlaylist
import androidx.media3.exoplayer.hls.playlist.HlsPlaylist
import androidx.media3.exoplayer.hls.playlist.HlsPlaylistParser
import androidx.media3.exoplayer.hls.playlist.HlsPlaylistParserFactory
import androidx.media3.exoplayer.upstream.ParsingLoadable
import java.io.InputStream

/** HLS parsing without `#EXT-X-I-FRAME-STREAM-INF` lines, which JioTV's players skip too. */
@OptIn(UnstableApi::class)
class NoIFramePlaylistParserFactory : HlsPlaylistParserFactory {
    private class Stripper(private val inner: ParsingLoadable.Parser<HlsPlaylist>) : ParsingLoadable.Parser<HlsPlaylist> {
        override fun parse(uri: Uri, input: InputStream): HlsPlaylist {
            val text = input.readBytes().toString(Charsets.UTF_8)
                .lineSequence().filterNot { it.startsWith("#EXT-X-I-FRAME-STREAM-INF") }.joinToString("\n")
            return inner.parse(uri, text.byteInputStream())
        }
    }

    override fun createPlaylistParser(): ParsingLoadable.Parser<HlsPlaylist> = Stripper(HlsPlaylistParser())

    override fun createPlaylistParser(
        multivariantPlaylist: HlsMultivariantPlaylist,
        previousMediaPlaylist: HlsMediaPlaylist?,
    ): ParsingLoadable.Parser<HlsPlaylist> = Stripper(HlsPlaylistParser(multivariantPlaylist, previousMediaPlaylist))
}

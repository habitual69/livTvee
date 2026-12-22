package dev.livtvee.tv.ui.theme

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.livtvee.tv.R

/**
 * Design tokens, ported from the desktop app's `src/theme.rs` so both apps look the same.
 * Type follows the Android TV scale: a 1080p TV is laid out at 960 x 540 dp, seen from the sofa.
 */
object Tok {
    // Colours (theme.rs)
    val Bg = Color(0xFF0C0C10)
    val Card = Color(0x96111218) // frosted glass panel
    val Surface = Color(0x12FFFFFF) // white lift layer
    val SurfaceBright = Color(0x22FFFFFF)
    val Popover = Color(0xEC1A1B21)
    val Text = Color(0xFFF5F5F7)
    val Text2 = Color(0xFFB8B8BE)
    val Muted = Color(0xFF98989F)
    val Dim = Color(0xFF84848C) // faintest allowed text colour
    val Ink = Color(0xFF141417) // text on the white focus fill
    val Primary = Color(0xFF409CFF)
    val Accent = Color(0xFFF2F2F5) // focus / primary fill
    val LiveRed = Color(0xFFFF453A)
    val Green = Color(0xFF30D158)
    val Amber = Color(0xFFFFD60A)
    val Divider = Color(0x14FFFFFF)
    // tvOS materials: unfocused buttons/tabs, and the frosted floating bar.
    val Material = Color(0x2EFFFFFF)
    val Glass = Color(0xC71C1D24)

    // Spacing
    val SpXs = 4.dp
    val SpS = 8.dp
    val SpM = 12.dp
    val SpL = 16.dp
    val SpXl = 24.dp
    val Sp2xl = 32.dp
    val Sp3xl = 48.dp

    // Overscan-safe page margins for TV (Android TV guidance: 48 dp sides, 27 dp top/bottom).
    val SafeH = 48.dp
    val SafeV = 27.dp

    // Radii
    val RM = 12.dp
    val RL = 18.dp

    // Type scale (TV)
    val FsDisplay = 34.sp
    val FsTitle = 20.sp
    val FsBody = 15.sp
    val FsSmall = 13.sp
    val FsMicro = 12.sp

    // Motion (seconds → ms): eased, 0.2–0.4 s, instant under reduced motion.
    const val MotionFast = 200
    const val MotionBase = 300

    val Inter = FontFamily(
        Font(R.font.inter_regular, FontWeight.Normal),
        Font(R.font.inter_semibold, FontWeight.SemiBold),
        Font(R.font.inter_bold, FontWeight.Bold),
    )
}

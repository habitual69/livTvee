package dev.livtvee.tv.app

import android.Manifest
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.view.KeyEvent
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.viewModels
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.List
import androidx.compose.material.icons.filled.DateRange
import androidx.compose.material.icons.filled.Favorite
import androidx.compose.material.icons.filled.Home
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.filled.Star
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.nativeKeyCode
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.tv.material3.ClickableSurfaceDefaults
import androidx.tv.material3.Icon
import androidx.tv.material3.Surface
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.Text
import dev.livtvee.tv.BuildConfig
import dev.livtvee.tv.app.AppViewModel.Page
import dev.livtvee.tv.ui.ChannelsPage
import dev.livtvee.tv.ui.GuidePage
import dev.livtvee.tv.ui.HomeScreen
import dev.livtvee.tv.ui.SearchPage
import dev.livtvee.tv.ui.SettingsPage
import dev.livtvee.tv.ui.components.AppButton
import dev.livtvee.tv.ui.components.TextFocus
import dev.livtvee.tv.ui.components.tryFocus
import dev.livtvee.tv.ui.player.PlayerScreen
import dev.livtvee.tv.ui.theme.LivTveeTheme
import dev.livtvee.tv.ui.theme.Tok
import dev.livtvee.tv.ui.theme.motionMs

class MainActivity : ComponentActivity() {
    private val vm: AppViewModel by viewModels()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (savedInstanceState == null) openFrom(intent)
        setContent { LivTveeTheme { App(vm) } }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        openFrom(intent)
    }

    /** A reminder notification opens its channel; debug builds also take `--es autoplay <id>`. */
    private fun openFrom(intent: Intent?) {
        intent?.getStringExtra(EXTRA_CHANNEL)?.let(vm::playWhenLoaded)
        if (BuildConfig.DEBUG) {
            intent?.getStringExtra("autoplay")?.let(vm::playWhenLoaded)
            // `--es page Settings` opens a page, for scripted checks.
            intent?.getStringExtra("page")?.let { name -> Page.entries.firstOrNull { it.name == name }?.let(vm::open) }
        }
    }

    override fun onStart() {
        super.onStart()
        AppVisibility.foreground = true
    }

    override fun onStop() {
        AppVisibility.foreground = false
        super.onStop()
    }
}

/** Menu pages in order; JioTV joins with its sign-in in the next milestone. */
private val menu: List<Pair<Page, ImageVector>> = listOf(
    Page.Home to Icons.Filled.Home,
    Page.Guide to Icons.Filled.DateRange,
    Page.Search to Icons.Filled.Search,
    Page.Samsung to Icons.Filled.PlayArrow,
    Page.Iptv to Icons.AutoMirrored.Filled.List,
    Page.Hd to Icons.Filled.Star,
    Page.Favourites to Icons.Filled.Favorite,
    Page.Settings to Icons.Filled.Settings,
)

@Composable
private fun App(vm: AppViewModel) {
    val page by vm.page.collectAsStateWithLifecycle()
    val playerOpen by vm.playerOpen.collectAsStateWithLifecycle()
    val notice by vm.notice.collectAsStateWithLifecycle()
    val digits by vm.digits.collectAsStateWithLifecycle()
    val settings by vm.settings.collectAsStateWithLifecycle()

    // Ask for notifications when the first reminder is set (Android 13+), so reminders
    // still arrive while the app is closed.
    val askNotify = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {}
    val wantsNotify = settings.reminders.isNotEmpty()
    LaunchedEffect(wantsNotify) {
        if (wantsNotify && Build.VERSION.SDK_INT >= 33) askNotify.launch(Manifest.permission.POST_NOTIFICATIONS)
    }

    Box(
        Modifier
            .fillMaxSize()
            .background(Brush.radialGradient(listOf(Color(0xFF1E2433), Tok.Bg), radius = 1800f))
            .onPreviewKeyEvent { e ->
                // Number keys tune a channel from anywhere, like a TV remote, except while typing.
                val code = e.key.nativeKeyCode
                if (TextFocus.active || code !in KeyEvent.KEYCODE_0..KeyEvent.KEYCODE_9) return@onPreviewKeyEvent false
                if (e.type == KeyEventType.KeyDown) vm.typeDigit(code - KeyEvent.KEYCODE_0)
                true
            },
    ) {
        if (playerOpen) PlayerScreen(vm) else Shell(vm, page)

        if (digits.isNotEmpty()) {
            Text(
                "CH $digits",
                style = MaterialTheme.typography.displaySmall,
                color = Tok.Text,
                modifier = Modifier
                    .align(Alignment.TopEnd)
                    .padding(top = Tok.SafeV + Tok.SpXl, end = Tok.SafeH)
                    .clip(RoundedCornerShape(Tok.RM))
                    .background(Tok.Popover)
                    .padding(horizontal = Tok.SpXl, vertical = Tok.SpM),
            )
        }
        notice?.let { NoticeCard(it, vm, Modifier.align(Alignment.TopEnd)) }
    }
}

/** The side menu and the chosen page beside it. */
@Composable
private fun Shell(vm: AppViewModel, page: Page) {
    val content = remember { FocusRequester() }
    var menuOpen by remember { mutableStateOf(false) }
    var moved by remember { mutableIntStateOf(0) }
    BackHandler(enabled = page != Page.Home) { vm.open(Page.Home) }
    // After choosing a page, focus goes to it (each page also focuses its own first item).
    LaunchedEffect(moved) {
        if (moved > 0) {
            withFrameNanos { }
            withFrameNanos { }
            if (menuOpen) content.tryFocus() // the page didn't take focus itself
        }
    }

    Box(Modifier.fillMaxSize()) {
        Box(Modifier.fillMaxSize().padding(start = MenuClosed).focusRequester(content).focusGroup()) {
            when (page) {
                Page.Home -> HomeScreen(vm)
                Page.Guide -> GuidePage(vm)
                Page.Search -> SearchPage(vm)
                Page.Settings -> SettingsPage(vm)
                Page.JioTv -> Unit
                else -> ChannelsPage(vm, page)
            }
        }
        AnimatedVisibility(menuOpen, enter = fadeIn(tween(motionMs(Tok.MotionFast))), exit = fadeOut(tween(motionMs(Tok.MotionFast)))) {
            Box(Modifier.fillMaxSize().background(Color(0xB3000000)))
        }
        SideMenu(page, menuOpen, { menuOpen = it }) {
            vm.open(it)
            moved++
        }
    }
}

private val MenuClosed = 72.dp
private val MenuOpen = 232.dp

/** Icons down the left; it widens with names while focused and opens on the current page. */
@Composable
private fun SideMenu(page: Page, open: Boolean, onOpenChange: (Boolean) -> Unit, onPick: (Page) -> Unit) {
    val current = remember { FocusRequester() }
    val width by animateDpAsState(if (open) MenuOpen else MenuClosed, tween(motionMs(Tok.MotionBase)), label = "menu")
    Column(
        Modifier
            .fillMaxHeight()
            .width(width)
            .background(if (open) Tok.Popover else Color.Transparent)
            .onFocusChanged { onOpenChange(it.hasFocus) }
            // Entering the menu always lands on the page you're on.
            .focusProperties { onEnter = { current.tryFocus() } }
            .focusGroup()
            .padding(vertical = Tok.SafeV, horizontal = Tok.SpM),
        verticalArrangement = Arrangement.spacedBy(Tok.SpXs, Alignment.CenterVertically),
    ) {
        menu.forEach { (p, icon) ->
            val selected = p == page
            Surface(
                onClick = { onPick(p) },
                modifier = Modifier.fillMaxWidth().height(44.dp).then(if (selected) Modifier.focusRequester(current) else Modifier),
                shape = ClickableSurfaceDefaults.shape(RoundedCornerShape(22.dp)),
                scale = ClickableSurfaceDefaults.scale(focusedScale = 1f),
                colors = ClickableSurfaceDefaults.colors(
                    containerColor = if (selected) Tok.SurfaceBright else Color.Transparent,
                    contentColor = if (selected) Tok.Text else Tok.Text2,
                    focusedContainerColor = Tok.Accent,
                    focusedContentColor = Tok.Ink,
                ),
            ) {
                Row(
                    Modifier.fillMaxSize().padding(horizontal = 12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(Tok.SpL),
                ) {
                    Icon(icon, contentDescription = p.label, modifier = Modifier.size(24.dp))
                    if (open) Text(p.label, style = MaterialTheme.typography.titleMedium, maxLines = 1)
                }
            }
        }
    }
}

/** A notice in the top corner. One with a button (a reminder, the sleep timer) takes focus. */
@Composable
private fun NoticeCard(n: AppViewModel.Notice, vm: AppViewModel, modifier: Modifier) {
    val button = remember { FocusRequester() }
    LaunchedEffect(n.id) { if (n.action != null) button.tryFocus() }
    Column(
        modifier
            .padding(top = Tok.SafeV, end = Tok.SafeH)
            .widthIn(max = 360.dp)
            .clip(RoundedCornerShape(Tok.RL))
            .background(Tok.Popover)
            .padding(horizontal = Tok.SpXl, vertical = Tok.SpL),
        verticalArrangement = Arrangement.spacedBy(Tok.SpXs),
    ) {
        Text(n.title, style = MaterialTheme.typography.titleMedium, color = Tok.Text)
        if (n.message.isNotBlank()) Text(n.message, style = MaterialTheme.typography.bodyMedium, color = Tok.Text2)
        val action = n.action
        if (action != null && n.actionLabel != null) {
            Row(Modifier.padding(top = Tok.SpS), horizontalArrangement = Arrangement.spacedBy(Tok.SpS)) {
                AppButton(n.actionLabel, {
                    vm.dismissNotice()
                    action()
                }, Modifier.focusRequester(button))
                AppButton("Dismiss", vm::dismissNotice)
            }
        }
    }
}

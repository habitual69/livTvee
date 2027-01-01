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
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.produceState
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.res.painterResource
import androidx.compose.material.icons.automirrored.filled.List
import androidx.compose.material.icons.filled.DateRange
import androidx.compose.material.icons.filled.Favorite
import androidx.compose.material.icons.filled.Home
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Star
import dev.livtvee.tv.R
import kotlinx.coroutines.delay
import java.text.DateFormat
import java.util.Date
import androidx.compose.foundation.layout.offset
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.draw.alpha
import dev.livtvee.tv.ui.components.FocusMemory
import dev.livtvee.tv.ui.components.LocalFocusMemory
import dev.livtvee.tv.ui.components.LocalPageAutoFocus
import dev.livtvee.tv.ui.components.LocalTopInset
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.tween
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
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Settings
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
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
import androidx.compose.ui.focus.focusRestorer
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp
import dev.livtvee.tv.ui.JioBlue
import dev.livtvee.tv.ui.JioTvPage
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.nativeKeyCode
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.unit.IntOffset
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
import dev.livtvee.tv.ui.components.hudButtonColors
import android.app.Activity
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.window.Dialog
import androidx.tv.material3.Button
import dev.livtvee.tv.ui.components.TextFocus
import dev.livtvee.tv.ui.components.tryFocus
import dev.livtvee.tv.ui.player.PlayerScreen
import dev.livtvee.tv.ui.PreferencesScreen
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

@Composable
private fun App(vm: AppViewModel) {
    val page by vm.page.collectAsStateWithLifecycle()
    val playerOpen by vm.playerOpen.collectAsStateWithLifecycle()
    val notice by vm.notice.collectAsStateWithLifecycle()
    val digits by vm.digits.collectAsStateWithLifecycle()
    val settings by vm.settings.collectAsStateWithLifecycle()
    val prefsOpen by vm.prefsOpen.collectAsStateWithLifecycle()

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
        // The browsing screen stays alive under the player, so closing the player returns to the
        // same page, scroll position, filters and focused card.
        if (prefsOpen) {
            PreferencesScreen(vm)
        } else {
            Shell(vm, page, playerOpen)
            if (playerOpen) PlayerScreen(vm)
        }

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

/**
 * The tvOS 18 layout: the page fills the screen, and a floating glass sidebar slides in from the
 * left when you press Left at the page's edge or Back. Moving through the sidebar opens each page.
 */
@Composable
private fun Shell(vm: AppViewModel, page: Page, playerOpen: Boolean) {
    val current = remember { FocusRequester() }
    var menuFocused by remember { mutableStateOf(false) }
    // Android focuses the top-left item at start, which would be the sidebar: keep it out of
    // reach until the page has had focus once.
    var armed by remember { mutableStateOf(false) }
    // Right in the sidebar goes back into the page, to the item last focused there.
    val pageFocus = remember { FocusRequester() }
    // Back from a page opens the sidebar; Back in the sidebar goes Home, then leaves the app.
    BackHandler(enabled = !playerOpen && (!menuFocused || page != Page.Home)) {
        if (!menuFocused) current.tryFocus() else vm.open(Page.Home)
    }
    // Back on Home's sidebar would leave the app: ask first.
    var confirmExit by remember { mutableStateOf(false) }
    BackHandler(enabled = !playerOpen && menuFocused && page == Page.Home) { confirmExit = true }
    if (confirmExit) ExitDialog(onDismiss = { confirmExit = false })
    // Each page keeps its own scroll position and filters, and remembers its focused card.
    val pages = rememberSaveableStateHolder()
    val memories = remember { HashMap<Page, FocusMemory>() }
    val memory = memories.getOrPut(page) { FocusMemory() }
    val backToPage = { if (!memory.restore()) pageFocus.tryFocus() }
    // Back from the player: focus returns to the card that was focused before it opened.
    var wasPlaying by remember { mutableStateOf(false) }
    LaunchedEffect(playerOpen) {
        if (playerOpen) {
            wasPlaying = true
        } else if (wasPlaying) {
            withFrameNanos { }
            backToPage()
        }
    }
    val scrim by animateFloatAsState(if (menuFocused) 1f else 0f, tween(motionMs(Tok.MotionBase)), label = "scrim")

    Box(
        Modifier
            .fillMaxSize()
            // Nothing under the player can take focus while it is open.
            .focusProperties { onEnter = { if (playerOpen) cancelFocusChange() } }
            .focusGroup(),
    ) {
        CompositionLocalProvider(LocalPageAutoFocus provides !menuFocused, LocalTopInset provides Tok.SafeV) {
            Box(Modifier.fillMaxSize().onFocusChanged { if (it.hasFocus) armed = true }.focusRequester(pageFocus).focusRestorer()) {
                pages.SaveableStateProvider(page.name) {
                  CompositionLocalProvider(LocalFocusMemory provides memory) {
                    when (page) {
                        Page.Home -> HomeScreen(vm)
                        Page.Guide -> GuidePage(vm)
                        Page.Search -> SearchPage(vm)
                        Page.Settings -> SettingsPage(vm)
                        Page.JioTv -> JioTvPage(vm)
                        else -> ChannelsPage(vm, page)
                    }
                  }
                }
            }
        }
        if (scrim > 0f) {
            Box(
                Modifier.fillMaxSize().graphicsLayer { alpha = scrim }
                    .background(Brush.horizontalGradient(0f to Color(0xE6000000), 0.55f to Color(0x66000000), 1f to Color(0x33000000))),
            )
        }
        Sidebar(page, current, menuFocused, armed, { menuFocused = it }, vm::open, onRight = backToPage)
    }
}

private class MenuItem(
    val page: Page,
    val icon: ImageVector,
    val label: String = page.label,
    /** A brand badge (text and colour) in place of the icon, like the app icons in tvOS. */
    val badge: Pair<String, Color>? = null,
)

private val mainItems = listOf(
    MenuItem(Page.Search, Icons.Filled.Search),
    MenuItem(Page.Home, Icons.Filled.Home, "Discover"),
    MenuItem(Page.Guide, Icons.Filled.DateRange),
    MenuItem(Page.Favourites, Icons.Filled.Favorite),
)

/** The "Channels & Apps" part of the tvOS sidebar: one entry per source. */
private val sourceItems = listOf(
    MenuItem(Page.JioTv, Icons.Filled.PlayArrow, badge = "Jio" to JioBlue),
    MenuItem(Page.Samsung, Icons.Filled.PlayArrow),
    MenuItem(Page.Iptv, Icons.AutoMirrored.Filled.List),
    MenuItem(Page.Hd, Icons.Filled.Star),
)

@Composable
private fun Sidebar(
    page: Page,
    current: FocusRequester,
    visible: Boolean,
    reachable: Boolean,
    onFocusChange: (Boolean) -> Unit,
    onOpen: (Page) -> Unit,
    onRight: () -> Unit,
) {
    val spec = tween<androidx.compose.ui.unit.Dp>(motionMs(Tok.MotionBase))
    val shift by animateDpAsState(if (visible) 0.dp else (-(SidebarWidth + Tok.SpL)), spec, label = "sidebar")
    val clock by produceState(System.currentTimeMillis()) {
        while (true) {
            value = System.currentTimeMillis()
            delay(60_000 - value % 60_000)
        }
    }
    Column(
        Modifier
            .padding(Tok.SpL)
            .offset { IntOffset(shift.roundToPx(), 0) }
            .width(SidebarWidth)
            .fillMaxHeight()
            .clip(RoundedCornerShape(28.dp))
            .background(Tok.Glass)
            .onFocusChanged { onFocusChange(it.hasFocus) }
            // The page sits under the sidebar, so the D-pad's own search can't find it: send
            // Right there directly.
            .onPreviewKeyEvent { e ->
                if (e.key == Key.DirectionRight) {
                    if (e.type == KeyEventType.KeyDown) onRight()
                    true
                } else {
                    false
                }
            }
            // Coming in from a page lands on the page's own entry.
            .focusProperties { onEnter = { current.tryFocus() } }
            .focusGroup()
            .padding(horizontal = 10.dp, vertical = 14.dp),
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        Row(Modifier.padding(start = 6.dp, end = 8.dp, bottom = Tok.SpM), verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.size(28.dp).clip(CircleShape).background(Color(0xFF1C1D26))) {
                Icon(painterResource(R.drawable.ic_launcher_foreground), contentDescription = null, tint = Color.Unspecified, modifier = Modifier.fillMaxSize())
            }
            Text("livTvee", style = MaterialTheme.typography.titleSmall, color = Tok.Text, modifier = Modifier.padding(start = 10.dp).weight(1f))
            Text(DateFormat.getTimeInstance(DateFormat.SHORT).format(Date(clock)), style = MaterialTheme.typography.bodySmall, color = Tok.Text2)
        }
        mainItems.forEach { SidebarEntry(it, it.page == page, current, reachable, onOpen) }
        Text("Channels", style = MaterialTheme.typography.labelMedium, color = Tok.Dim, modifier = Modifier.padding(start = 12.dp, top = Tok.SpM, bottom = Tok.SpXs))
        sourceItems.forEach { SidebarEntry(it, it.page == page, current, reachable, onOpen) }
        Box(Modifier.weight(1f))
        SidebarEntry(MenuItem(Page.Settings, Icons.Filled.Settings), page == Page.Settings, current, reachable, onOpen)
    }
}

private val SidebarWidth = 220.dp

@Composable
private fun SidebarEntry(item: MenuItem, selected: Boolean, current: FocusRequester, reachable: Boolean, onOpen: (Page) -> Unit) {
    var focused by remember { mutableStateOf(false) }
    Surface(
        onClick = { onOpen(item.page) },
        modifier = Modifier
            .fillMaxWidth()
            .height(38.dp)
            .then(if (selected) Modifier.focusRequester(current) else Modifier)
            .focusProperties { canFocus = reachable }
            .onFocusChanged {
                focused = it.isFocused
                // tvOS: moving onto an entry opens its page.
                if (it.isFocused && !selected) onOpen(item.page)
            },
        shape = ClickableSurfaceDefaults.shape(RoundedCornerShape(12.dp)),
        scale = ClickableSurfaceDefaults.scale(focusedScale = 1.04f),
        colors = ClickableSurfaceDefaults.colors(
            containerColor = if (selected) Tok.Material else Color.Transparent,
            contentColor = Tok.Text,
            focusedContainerColor = Tok.Accent,
            focusedContentColor = Tok.Ink,
        ),
    ) {
        Row(Modifier.fillMaxSize().padding(horizontal = 6.dp), verticalAlignment = Alignment.CenterVertically) {
            Box(
                Modifier.size(26.dp).clip(CircleShape).background(item.badge?.second ?: if (focused) Color(0x1F000000) else Tok.Material),
                contentAlignment = Alignment.Center,
            ) {
                val badge = item.badge
                if (badge != null) {
                    Text(badge.first, color = Color.White, fontSize = 9.sp, fontWeight = FontWeight.Bold)
                } else {
                    Icon(item.icon, contentDescription = null, modifier = Modifier.size(15.dp))
                }
            }
            Text(item.label, style = MaterialTheme.typography.titleSmall, maxLines = 1, modifier = Modifier.padding(start = 10.dp))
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

/** "Leave livTvee?" with Cancel focused, so a stray Back press doesn't close the app. */
@Composable
private fun ExitDialog(onDismiss: () -> Unit) {
    val activity = LocalContext.current as? Activity
    val cancel = remember { FocusRequester() }
    LaunchedEffect(Unit) { cancel.tryFocus() }
    Dialog(onDismissRequest = onDismiss) {
        Column(
            Modifier
                .width(420.dp)
                .clip(RoundedCornerShape(Tok.RL + 6.dp))
                .background(Tok.Popover)
                .padding(Tok.Sp2xl),
            verticalArrangement = Arrangement.spacedBy(Tok.SpL),
        ) {
            Text("Leave livTvee?", style = MaterialTheme.typography.headlineSmall, color = Tok.Text)
            Text("You can come back to it from the TV's home screen.", style = MaterialTheme.typography.bodyMedium, color = Tok.Text2)
            Row(horizontalArrangement = Arrangement.spacedBy(Tok.SpM)) {
                Button(onClick = onDismiss, modifier = Modifier.focusRequester(cancel), colors = hudButtonColors()) { Text("Cancel") }
                Button(onClick = { activity?.finish() }, colors = hudButtonColors()) { Text("Exit") }
            }
        }
    }
}

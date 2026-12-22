package dev.livtvee.tv.app

import android.os.Bundle
import android.view.KeyEvent
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.viewModels
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.nativeKeyCode
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.Text
import dev.livtvee.tv.BuildConfig
import dev.livtvee.tv.ui.HomeScreen
import dev.livtvee.tv.ui.player.PlayerScreen
import dev.livtvee.tv.ui.theme.LivTveeTheme
import dev.livtvee.tv.ui.theme.Tok

class MainActivity : ComponentActivity() {
    private val vm: AppViewModel by viewModels()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Debug builds: `adb shell am start -n … --es autoplay sam:IN2100002GD` opens a channel.
        if (savedInstanceState == null && BuildConfig.DEBUG) intent.getStringExtra("autoplay")?.let(vm::playWhenLoaded)
        setContent {
            LivTveeTheme {
                val screen by vm.screen.collectAsStateWithLifecycle()
                val toast by vm.toast.collectAsStateWithLifecycle()
                val digits by vm.digits.collectAsStateWithLifecycle()
                // Number keys tune a channel from anywhere, like a TV remote.
                Box(
                    Modifier.fillMaxSize().background(Tok.Bg).onPreviewKeyEvent { e ->
                        val code = e.key.nativeKeyCode
                        if (code !in KeyEvent.KEYCODE_0..KeyEvent.KEYCODE_9) return@onPreviewKeyEvent false
                        if (e.type == KeyEventType.KeyDown) vm.typeDigit(code - KeyEvent.KEYCODE_0)
                        true
                    },
                ) {
                    when (screen) {
                        AppViewModel.Screen.Home -> HomeScreen(vm)
                        AppViewModel.Screen.Player -> PlayerScreen(vm)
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
                    toast?.let {
                        Text(
                            it,
                            style = MaterialTheme.typography.bodyLarge,
                            color = Tok.Text,
                            modifier = Modifier
                                .align(Alignment.TopCenter)
                                .padding(top = Tok.SafeV)
                                .clip(RoundedCornerShape(Tok.RL))
                                .background(Tok.Popover)
                                .padding(horizontal = Tok.SpXl, vertical = Tok.SpM),
                        )
                    }
                }
            }
        }
    }

}

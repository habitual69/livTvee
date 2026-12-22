package dev.livtvee.tv.app

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import dev.livtvee.tv.ui.HomeScreen
import dev.livtvee.tv.ui.theme.LivTveeTheme

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContent {
            LivTveeTheme {
                HomeScreen()
            }
        }
    }
}

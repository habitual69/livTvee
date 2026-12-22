package dev.livtvee.tv.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.tv.material3.Button
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.Text
import dev.livtvee.tv.BuildConfig
import dev.livtvee.tv.ui.theme.Tok

/** Milestone 1 placeholder: the app shell, theme and focus behaviour on a remote. */
@Composable
fun HomeScreen() {
    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(
                Brush.radialGradient(
                    colors = listOf(Color(0xFF1E2433), Tok.Bg),
                    radius = 1600f,
                ),
            )
            .padding(horizontal = Tok.SafeH, vertical = Tok.SafeV),
        verticalArrangement = Arrangement.spacedBy(Tok.SpXl),
    ) {
        Text("livTvee", style = MaterialTheme.typography.displaySmall, color = Tok.Text)
        Text(
            "Samsung TV Plus, JioTV and free IPTV on your TV.",
            style = MaterialTheme.typography.bodyLarge,
            color = Tok.Text2,
        )
        Row(horizontalArrangement = Arrangement.spacedBy(Tok.SpL)) {
            listOf("JioTV", "Samsung TV+", "Free IPTV").forEach { label ->
                Button(onClick = {}) { Text(label) }
            }
        }
        Text("Version ${BuildConfig.VERSION_NAME}", style = MaterialTheme.typography.labelSmall, color = Tok.Dim)
    }
}

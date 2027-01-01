package dev.livtvee.tv.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.tv.material3.Button
import androidx.tv.material3.ButtonDefaults
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.Text
import dev.livtvee.tv.app.AppViewModel
import dev.livtvee.tv.app.AppViewModel.Page
import dev.livtvee.tv.ui.components.ActivityIndicator
import dev.livtvee.tv.ui.components.AppButton
import dev.livtvee.tv.ui.components.AutoFocus
import dev.livtvee.tv.ui.components.TextInput
import dev.livtvee.tv.ui.theme.Tok

/** JioTV: the channel grid once signed in, otherwise the sign-in. */
@Composable
fun JioTvPage(vm: AppViewModel) {
    val sources by vm.sources.collectAsStateWithLifecycle()
    vm.jioSignIn.collectAsStateWithLifecycle().value // recompose after sign-in and sign-out
    if (vm.jioSignedIn) ChannelsPage(vm, Page.JioTv) else JioSignInPage(vm, sources.loadingJio)
}

/**
 * The desktop's two-step sign-in, laid out like a tvOS sign-in screen: what to do on the left,
 * the form on the right. Number pad entry works with the remote's digits and the TV keyboard.
 */
@Composable
private fun JioSignInPage(vm: AppViewModel, loading: Boolean) {
    val st by vm.jioSignIn.collectAsStateWithLifecycle()
    var otp by rememberSaveable(st.otpSent) { mutableStateOf("") }
    val field = remember { FocusRequester() }
    AutoFocus(field, st.otpSent to st.deviceLimit)

    Row(Modifier.fillMaxSize().padding(horizontal = Tok.SafeH, vertical = Tok.SafeV), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f).padding(end = Tok.Sp3xl), horizontalAlignment = Alignment.Start) {
            Box(
                Modifier.size(84.dp).clip(RoundedCornerShape(22.dp)).background(JioBlue),
                contentAlignment = Alignment.Center,
            ) {
                Text("Jio", color = Color.White, fontSize = 28.sp, fontWeight = FontWeight.Bold)
            }
            Text(
                if (st.otpSent) "STEP 2 OF 2" else "STEP 1 OF 2",
                style = MaterialTheme.typography.labelMedium,
                color = Tok.Dim,
                modifier = Modifier.padding(top = Tok.SpXl),
            )
            Text(
                if (st.otpSent) "Enter your code" else "Sign in with your Jio number",
                style = MaterialTheme.typography.headlineMedium,
                color = Tok.Text,
                modifier = Modifier.padding(top = Tok.SpXs),
            )
            Text(
                if (st.otpSent) {
                    "We sent a 6-digit code by SMS to +91 ${formatPhone(st.phone)}. It can take a few seconds to arrive."
                } else {
                    "Use the Jio mobile number your plan is on. JioFiber landline numbers don't work here."
                },
                style = MaterialTheme.typography.bodyLarge,
                color = Tok.Text2,
                modifier = Modifier.padding(top = Tok.SpM),
            )
            Text(
                "Standard SMS rates may apply. Your number is only sent to Jio.",
                style = MaterialTheme.typography.bodySmall,
                color = Tok.Dim,
                modifier = Modifier.padding(top = Tok.SpL),
            )
        }
        Column(
            Modifier
                .width(380.dp)
                .clip(RoundedCornerShape(Tok.RL + 6.dp))
                .background(Tok.Glass)
                .padding(Tok.SpXl),
            verticalArrangement = Arrangement.spacedBy(Tok.SpM),
        ) {
            if (loading) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Tok.SpM)) {
                    ActivityIndicator(size = 22.dp)
                    Text("Loading your channels…", color = Tok.Text2)
                }
            }
            if (!st.otpSent) {
                Text("Jio mobile number", style = MaterialTheme.typography.titleSmall, color = Tok.Text2)
                TextInput(
                    value = st.phone,
                    onChange = vm::jioPhoneChanged,
                    placeholder = "10-digit number",
                    keyboard = KeyboardType.Phone,
                    onDone = vm::jioSendOtp,
                    modifier = Modifier.fillMaxWidth().focusRequester(field),
                )
            } else {
                Text("One-time code", style = MaterialTheme.typography.titleSmall, color = Tok.Text2)
                TextInput(
                    value = otp,
                    onChange = { otp = it.filter(Char::isDigit).take(6) },
                    placeholder = "6-digit code",
                    keyboard = KeyboardType.NumberPassword,
                    onDone = { vm.jioVerifyOtp(otp) },
                    modifier = Modifier.fillMaxWidth().then(if (st.deviceLimit) Modifier else Modifier.focusRequester(field)),
                )
            }
            st.message?.let {
                Text(it, style = MaterialTheme.typography.bodyMedium, color = if (st.ok) Tok.Green else Tok.Amber)
            }
            if (st.deviceLimit) {
                Button(
                    onClick = vm::jioExpireOtherDevices,
                    enabled = !st.busy,
                    modifier = Modifier.fillMaxWidth().focusRequester(field),
                    colors = ButtonDefaults.colors(
                        containerColor = Tok.Amber.copy(alpha = 0.22f),
                        contentColor = Tok.Text,
                        focusedContainerColor = Tok.Amber,
                        focusedContentColor = Tok.Ink,
                    ),
                    scale = ButtonDefaults.scale(focusedScale = 1.04f),
                ) { Text("Sign out other devices & continue") }
            }
            Button(
                onClick = { if (st.otpSent) vm.jioVerifyOtp(otp) else vm.jioSendOtp() },
                enabled = !st.busy,
                modifier = Modifier.fillMaxWidth(),
                colors = ButtonDefaults.colors(
                    containerColor = Tok.Accent.copy(alpha = 0.9f),
                    contentColor = Tok.Ink,
                    focusedContainerColor = Color.White,
                    focusedContentColor = Tok.Ink,
                ),
                scale = ButtonDefaults.scale(focusedScale = 1.04f),
            ) {
                Text(
                    when {
                        st.busy && st.otpSent -> "Verifying…"
                        st.busy -> "Sending code…"
                        st.otpSent -> "Verify & sign in"
                        else -> "Send code"
                    },
                )
            }
            if (st.otpSent) {
                Row(horizontalArrangement = Arrangement.spacedBy(Tok.SpS)) {
                    AppButton("Change number", vm::jioChangeNumber)
                    AppButton("Resend code", vm::jioSendOtp)
                }
            }
            AppButton("Continue with free channels", { vm.open(Page.Samsung) }, Modifier.fillMaxWidth())
        }
    }
}

/** JioTV's brand blue, for its badge in the sidebar and on the sign-in screen. */
val JioBlue = Color(0xFF0F3CC9)

private fun formatPhone(p: String) = if (p.length == 10) "${p.take(5)} ${p.drop(5)}" else p

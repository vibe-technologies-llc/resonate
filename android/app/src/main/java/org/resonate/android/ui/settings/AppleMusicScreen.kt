package org.resonate.android.ui.settings

import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.Logout
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.CloudOff
import androidx.compose.material.icons.rounded.ErrorOutline
import androidx.compose.material3.Button
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.lifecycle.ViewModel
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import org.resonate.android.AppleMusicAccount
import org.resonate.android.Bidi
import org.resonate.android.AppleMusicCodeAsking
import org.resonate.android.AppleMusicCodeSent
import org.resonate.android.AppleMusicSigning
import org.resonate.android.AppleMusicStep
import org.resonate.android.R
import org.resonate.android.appleMusicCodeIn
import org.resonate.android.nativecore.MusicProvider
import org.resonate.android.ui.components.Page
import org.resonate.android.ui.resonateViewModel
import org.resonate.android.words

private const val UNBROKEN_SPACE = '\u00a0'
private const val UNBROKEN_HYPHEN = '\u2011'

internal fun unbroken(number: String): String =
    number.replace(' ', UNBROKEN_SPACE).replace('-', UNBROKEN_HYPHEN)

@Immutable
class AppleMusicTyped(val appleId: String = "", val password: String = "", val code: String = "") {
    fun withAppleId(value: String) = AppleMusicTyped(value, password, code)

    fun withPassword(value: String) = AppleMusicTyped(appleId, value, code)

    fun withCode(value: String) = AppleMusicTyped(appleId, password, value)

    val signsIn: Boolean
        get() = appleId.isNotBlank() && password.isNotEmpty()

    val verifies: Boolean
        get() = appleMusicCodeIn(code) != null
}

class AppleMusicViewModel(
    private val account: AppleMusicAccount,
    val online: StateFlow<Boolean>,
    private val turnOnline: () -> Unit,
) : ViewModel() {
    val signing = account.signing

    var typed by mutableStateOf(AppleMusicTyped())
        private set

    init {
        viewModelScope.launch { signing.collect(::forgetWhatIsSpent) }
    }

    private fun forgetWhatIsSpent(now: AppleMusicSigning) {
        typed =
            when {
                now.signedIn -> AppleMusicTyped()
                now.step == AppleMusicStep.SigningIn -> typed
                now.step is AppleMusicStep.Code && now.step.asking != null -> typed
                else -> AppleMusicTyped(appleId = typed.appleId)
            }
    }

    fun type(change: (AppleMusicTyped) -> AppleMusicTyped) {
        typed = change(typed)
    }

    fun signIn() {
        if (typed.signsIn) account.signIn(typed.appleId.trim(), typed.password)
    }

    fun verify() {
        appleMusicCodeIn(typed.code)?.let(account::verify)
    }

    fun textCode() = account.textCode()

    fun cancel() = account.leave()

    fun signOut() = account.signOut()

    fun goOnline() = turnOnline()

    public override fun onCleared() {
        typed = AppleMusicTyped()
        account.leave()
    }
}

@Immutable
class AppleMusicState(val signing: AppleMusicSigning, val typed: AppleMusicTyped, val online: Boolean)

interface AppleMusicPresses {
    fun typeAppleId(value: String)

    fun typeApplePassword(value: String)

    fun typeAppleCode(value: String)

    fun signInToAppleMusic()

    fun verifyAppleCode()

    fun textAppleCode()

    fun cancelAppleSignIn()

    fun signOutOfAppleMusic()

    fun goOnlineForAppleMusic()
}

private class ModelAppleMusicPresses(private val model: AppleMusicViewModel) : AppleMusicPresses {
    override fun typeAppleId(value: String) = model.type { it.withAppleId(value) }

    override fun typeApplePassword(value: String) = model.type { it.withPassword(value) }

    override fun typeAppleCode(value: String) = model.type { it.withCode(value) }

    override fun signInToAppleMusic() = model.signIn()

    override fun verifyAppleCode() = model.verify()

    override fun textAppleCode() = model.textCode()

    override fun cancelAppleSignIn() = model.cancel()

    override fun signOutOfAppleMusic() = model.signOut()

    override fun goOnlineForAppleMusic() = model.goOnline()
}

@Composable
fun AppleMusicScreen() {
    val model =
        resonateViewModel(key = "apple-music") { resonate ->
            val features = resonate.features
            AppleMusicViewModel(features.appleMusic, features.online) { features.setOnline(true) }
        }
    val signing by model.signing.collectAsStateWithLifecycle()
    val online by model.online.collectAsStateWithLifecycle()
    val presses = remember(model) { ModelAppleMusicPresses(model) }
    AppleMusicPage(AppleMusicState(signing, model.typed, online), presses)
}

@Composable
fun AppleMusicPage(state: AppleMusicState, presses: AppleMusicPresses) {
    var leaving by rememberSaveable { mutableStateOf(false) }
    val signing = state.signing
    val code = signing.step as? AppleMusicStep.Code
    Page(providerName(MusicProvider.APPLE_MUSIC), supplied = true) { padding ->
        SettingsList(padding, Modifier.testTag("apple-music-list")) {
            item(key = "about") { Note(stringResource(R.string.apple_music_about)) }
            if (!state.online && !signing.signedIn) {
                item(key = "online-off") {
                    NoticeCard(
                        Icons.Rounded.CloudOff,
                        stringResource(R.string.apple_music_online_is_off),
                        action = stringResource(R.string.search_turn_on),
                        onAction = presses::goOnlineForAppleMusic,
                    )
                }
            }
            signing.refusal?.let { refusal ->
                item(key = "refusal") {
                    NoticeCard(
                        Icons.Rounded.ErrorOutline,
                        refusal,
                        Modifier.semantics { liveRegion = LiveRegionMode.Assertive }.testTag("apple-music-refusal"),
                        error = true,
                    )
                }
            }
            when {
                code != null -> codeStep(code, state.typed, presses)
                signing.signedIn -> signedIn { leaving = true }
                else -> form(signing.step == AppleMusicStep.SigningIn, state.typed, state.online, presses)
            }
            item(key = "kept") { Footnote(stringResource(R.string.apple_music_kept)) }
        }
    }
    if (leaving) {
        ConfirmDialog(
            title = stringResource(R.string.apple_music_sign_out_question),
            text = stringResource(R.string.apple_music_sign_out_detail),
            confirm = stringResource(R.string.apple_music_sign_out),
            icon = Icons.AutoMirrored.Rounded.Logout,
            onConfirm = presses::signOutOfAppleMusic,
            onDismiss = { leaving = false },
        )
    }
}

private fun LazyListScope.signedIn(onSignOut: () -> Unit) {
    item(key = "signed-in") {
        SettingRow(
            title = stringResource(R.string.apple_music_signed_in),
            icon = Icons.Rounded.CheckCircle,
            supporting = stringResource(R.string.apple_music_signed_in_detail),
            modifier = Modifier.testTag("apple-music-signed-in"),
        )
    }
    item(key = "sign-out") {
        ButtonRow {
            FilledTonalButton(onClick = onSignOut, modifier = Modifier.testTag("apple-music-sign-out")) {
                Text(stringResource(R.string.apple_music_sign_out))
            }
        }
    }
}

private fun LazyListScope.form(
    busy: Boolean,
    typed: AppleMusicTyped,
    online: Boolean,
    presses: AppleMusicPresses,
) {
    item(key = "apple-id") {
        Field(
            value = typed.appleId,
            onValueChange = presses::typeAppleId,
            label = stringResource(R.string.apple_music_apple_id),
            supporting = stringResource(R.string.apple_music_apple_id_detail),
            enabled = !busy,
            keyboardType = KeyboardType.Email,
            modifier = Modifier.testTag("apple-music-apple-id"),
        )
    }
    item(key = "password") {
        Field(
            value = typed.password,
            onValueChange = presses::typeApplePassword,
            label = stringResource(R.string.provider_field_password),
            secret = true,
            enabled = !busy,
            onDone = presses::signInToAppleMusic,
            modifier = Modifier.testTag("apple-music-password"),
        )
    }
    item(key = "sign-in") {
        ButtonRow {
            if (busy) CancelButton(presses)
            Button(
                onClick = presses::signInToAppleMusic,
                enabled = !busy && online && typed.signsIn,
                modifier = Modifier.testTag("apple-music-sign-in"),
            ) {
                Asking(busy, R.string.apple_music_sign_in, R.string.apple_music_signing_in)
            }
        }
    }
}

private fun LazyListScope.codeStep(
    step: AppleMusicStep.Code,
    typed: AppleMusicTyped,
    presses: AppleMusicPresses,
) {
    val waiting = step.asking != null
    item(key = "code-sent") {
        Note(
            when (val sent = step.sent) {
                AppleMusicCodeSent.ToOwnDevices -> stringResource(R.string.apple_music_code_on_your_devices)
                is AppleMusicCodeSent.Texted ->
                    sent.number?.let { stringResource(R.string.apple_music_code_texted_to, Bidi.leftToRight(unbroken(it))) }
                        ?: stringResource(R.string.apple_music_code_texted)
            },
            Modifier.semantics { liveRegion = LiveRegionMode.Polite },
        )
    }
    item(key = "code") {
        Field(
            value = typed.code,
            onValueChange = presses::typeAppleCode,
            label = stringResource(R.string.apple_music_code),
            supporting = stringResource(R.string.apple_music_code_detail),
            enabled = !waiting,
            keyboardType = KeyboardType.Number,
            onDone = presses::verifyAppleCode,
            modifier = Modifier.testTag("apple-music-code"),
        )
    }
    item(key = "code-actions") {
        ButtonRow {
            CancelButton(presses)
            OutlinedButton(
                onClick = presses::textAppleCode,
                enabled = !waiting,
                modifier = Modifier.testTag("apple-music-text"),
            ) {
                Asking(
                    step.asking == AppleMusicCodeAsking.TEXTING,
                    R.string.apple_music_text_me,
                    R.string.apple_music_texting,
                )
            }
            Button(
                onClick = presses::verifyAppleCode,
                enabled = !waiting && typed.verifies,
                modifier = Modifier.testTag("apple-music-verify"),
            ) {
                Asking(
                    step.asking == AppleMusicCodeAsking.VERIFYING,
                    R.string.apple_music_verify,
                    R.string.apple_music_verifying,
                )
            }
        }
    }
}

@Composable
private fun CancelButton(presses: AppleMusicPresses) {
    TextButton(onClick = presses::cancelAppleSignIn, modifier = Modifier.testTag("apple-music-cancel")) {
        Text(stringResource(R.string.settings_cancel))
    }
}

@Composable
private fun Asking(asking: Boolean, still: Int, meanwhile: Int) {
    if (asking) {
        SmallLoading()
        Spacer(Modifier.width(8.dp))
    }
    Text(stringResource(if (asking) meanwhile else still))
}

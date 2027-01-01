package org.resonate.android

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import org.resonate.android.nativecore.AppleMusicSignIn
import org.resonate.android.nativecore.MobilePlayerInterface

private const val CODE_DIGITS = 6

sealed interface AppleMusicCodeSent {
    data object ToOwnDevices : AppleMusicCodeSent

    data class Texted(val number: String?) : AppleMusicCodeSent
}

enum class AppleMusicCodeAsking {
    VERIFYING,
    TEXTING,
}

sealed interface AppleMusicStep {
    data object Form : AppleMusicStep

    data object SigningIn : AppleMusicStep

    data class Code(val sent: AppleMusicCodeSent, val asking: AppleMusicCodeAsking? = null) : AppleMusicStep
}

data class AppleMusicSigning(
    val step: AppleMusicStep = AppleMusicStep.Form,
    val refusal: String? = null,
    val signedIn: Boolean = false,
)

fun appleMusicCodeIn(typed: String): String? =
    typed
        .filterNot { it.isWhitespace() || it == '-' }
        .takeIf { code -> code.length == CODE_DIGITS && code.all { it in '0'..'9' } }

class AppleMusicAccount(
    private val scope: CoroutineScope,
    private val asking: suspend (suspend (MobilePlayerInterface) -> Unit) -> Unit,
    private val settled: (signedIn: Boolean) -> Unit,
    private val failed: (Throwable) -> Unit,
) {
    private val state = MutableStateFlow(AppleMusicSigning())
    val signing: StateFlow<AppleMusicSigning> = state.asStateFlow()

    private val turn = Any()
    private var attempt = 0

    fun read(native: MobilePlayerInterface): Boolean {
        val signedIn = native.appleMusicSignedIn()
        state.update { it.copy(signedIn = signedIn) }
        return signedIn
    }

    fun signIn(appleId: String, password: String) {
        if (state.value.step != AppleMusicStep.Form) return
        ask(AppleMusicStep.SigningIn) { it.beginAppleMusicSignIn(appleId, password) }
    }

    fun textCode() {
        val standing = standingCode() ?: return
        ask(standing.copy(asking = AppleMusicCodeAsking.TEXTING)) { it.textAppleMusicCode() }
    }

    fun verify(code: String) {
        val standing = standingCode() ?: return
        ask(standing.copy(asking = AppleMusicCodeAsking.VERIFYING)) { it.verifyAppleMusicCode(code) }
    }

    fun leave() {
        val leaving = state.value.step != AppleMusicStep.Form
        nextAttempt(AppleMusicStep.Form)
        if (leaving) launched { it.cancelAppleMusicSignIn() }
    }

    fun signOut() {
        nextAttempt(AppleMusicStep.Form)
        launched { native ->
            try {
                native.signOutOfAppleMusic()
            } finally {
                settled(read(native))
            }
        }
    }

    private fun standingCode(): AppleMusicStep.Code? =
        (state.value.step as? AppleMusicStep.Code)?.takeIf { it.asking == null }

    private fun nextAttempt(step: AppleMusicStep): Int =
        synchronized(turn) {
            state.update { it.copy(step = step, refusal = null) }
            attempt += 1
            attempt
        }

    private fun stepOf(mine: Int, refusal: String? = null, step: (AppleMusicStep) -> AppleMusicStep): Boolean =
        synchronized(turn) {
            if (mine != attempt) return false
            state.update { it.copy(step = step(it.step), refusal = refusal) }
            true
        }

    private fun ask(meanwhile: AppleMusicStep, question: (MobilePlayerInterface) -> AppleMusicSignIn) {
        val mine = nextAttempt(meanwhile)
        scope.launch {
            try {
                asking { native -> answered(native, mine, question(native)) }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                if (stepOf(mine) { AppleMusicStep.Form }) failed(failure)
            }
        }
    }

    private fun answered(native: MobilePlayerInterface, mine: Int, answer: AppleMusicSignIn) {
        when (answer) {
            AppleMusicSignIn.SignedIn -> {
                settled(read(native))
                stepOf(mine) { AppleMusicStep.Form }
            }
            AppleMusicSignIn.CodeOnYourDevices -> codeSent(mine, AppleMusicCodeSent.ToOwnDevices)
            is AppleMusicSignIn.CodeTexted -> codeSent(mine, AppleMusicCodeSent.Texted(answer.number))
            is AppleMusicSignIn.Refused ->
                stepOf(mine, answer.sentence) { step ->
                    (step as? AppleMusicStep.Code)?.takeIf { answer.codeStands }?.copy(asking = null)
                        ?: AppleMusicStep.Form
                }
            AppleMusicSignIn.Abandoned -> stepOf(mine) { AppleMusicStep.Form }
        }
    }

    private fun codeSent(mine: Int, sent: AppleMusicCodeSent) {
        stepOf(mine) { AppleMusicStep.Code(sent) }
    }

    private fun launched(action: (MobilePlayerInterface) -> Unit) {
        scope.launch {
            try {
                asking { action(it) }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                failed(failure)
            }
        }
    }
}

package org.resonate.android

import java.io.IOException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.resonate.android.nativecore.AppleMusicRefusal
import org.resonate.android.nativecore.AppleMusicSignIn
import org.resonate.android.nativecore.MobilePlayerInterface

private const val APPLE_ID = "listener@example.com"
private const val PASSWORD = "not-a-real-one"

class AppleMusicAccountTest {
    private class FakeApple : MobilePlayerInterface by nativeUnanswered() {
        val asked = mutableListOf<String>()
        var holdsASession = false
        var onBegin: () -> AppleMusicSignIn = { AppleMusicSignIn.CodeOnYourDevices }
        var onText: () -> AppleMusicSignIn = { AppleMusicSignIn.CodeTexted("•• 42") }
        var onVerify: () -> AppleMusicSignIn = {
            holdsASession = true
            AppleMusicSignIn.SignedIn
        }

        override fun appleMusicSignedIn(): Boolean = holdsASession

        override fun beginAppleMusicSignIn(appleId: String, password: String): AppleMusicSignIn {
            asked += "begin"
            return onBegin()
        }

        override fun textAppleMusicCode(): AppleMusicSignIn {
            asked += "text"
            return onText()
        }

        override fun verifyAppleMusicCode(code: String): AppleMusicSignIn {
            asked += "verify $code"
            return onVerify()
        }

        override fun cancelAppleMusicSignIn() {
            asked += "cancel"
        }

        override fun signOutOfAppleMusic() {
            asked += "sign out"
            holdsASession = false
        }
    }

    private val apple = FakeApple()
    private val settled = mutableListOf<Boolean>()
    private val failed = mutableListOf<Throwable>()
    private val account =
        AppleMusicAccount(
            CoroutineScope(Dispatchers.Unconfined),
            asking = { it(apple) },
            settled = { settled += it },
            failed = { failed += it },
        )

    private val step
        get() = account.signing.value.step

    @Test
    fun aSignInAsksForACodeNamesWhereItWentAndEndsSignedIn() {
        account.signIn(APPLE_ID, PASSWORD)
        assertEquals(AppleMusicStep.Code(AppleMusicCodeSent.ToOwnDevices), step)

        account.textCode()
        assertEquals(AppleMusicStep.Code(AppleMusicCodeSent.Texted("•• 42")), step)

        account.verify("123456")
        assertEquals(AppleMusicSigning(signedIn = true), account.signing.value)
        assertEquals(listOf(true), settled)
        assertEquals(listOf("begin", "text", "verify 123456"), apple.asked)
    }

    @Test
    fun aWrongCodeLeavesItsStepStandingAndALapsedOneReturnsToTheForm() {
        val refused = AppleMusicSignIn.Refused(AppleMusicRefusal.WRONG_CODE, "Wrong code", codeStands = true)
        account.signIn(APPLE_ID, PASSWORD)

        apple.onVerify = { refused }
        account.verify("000000")
        assertEquals(AppleMusicStep.Code(AppleMusicCodeSent.ToOwnDevices), step)
        assertEquals("Wrong code", account.signing.value.refusal)

        apple.onVerify = { refused.copy(codeStands = false) }
        account.verify("000000")
        assertEquals(AppleMusicStep.Form, step)
        assertEquals("Wrong code", account.signing.value.refusal)
        assertFalse(account.signing.value.signedIn)
    }

    @Test
    fun anAttemptLeftWhileItIsAskedNeverBringsItsCodeStepBack() {
        apple.onBegin = {
            account.leave()
            AppleMusicSignIn.CodeOnYourDevices
        }

        account.signIn(APPLE_ID, PASSWORD)

        assertEquals(AppleMusicSigning(), account.signing.value)
        assertEquals(listOf("begin", "cancel"), apple.asked)
    }

    @Test
    fun aSupersededAttemptsAnswerIsPassedOver() {
        val first = CompletableDeferred<Unit>()
        val waits = ArrayDeque(listOf(first, CompletableDeferred(Unit), CompletableDeferred(Unit)))
        val slow =
            AppleMusicAccount(
                CoroutineScope(Dispatchers.Unconfined),
                asking = { question ->
                    waits.removeFirst().await()
                    question(apple)
                },
                settled = { settled += it },
                failed = { failed += it },
            )

        slow.signIn(APPLE_ID, PASSWORD)
        slow.leave()
        slow.signIn(APPLE_ID, PASSWORD)
        apple.onBegin = { AppleMusicSignIn.Refused(AppleMusicRefusal.WRONG_PASSWORD, "Too late", false) }
        first.complete(Unit)

        assertEquals(AppleMusicStep.Code(AppleMusicCodeSent.ToOwnDevices), slow.signing.value.step)
        assertNull(slow.signing.value.refusal)
    }

    @Test
    fun aSecondPressWhileAnAnswerIsAwaitedAsksNothing() {
        apple.onBegin = {
            account.signIn(APPLE_ID, PASSWORD)
            account.textCode()
            account.verify("123456")
            AppleMusicSignIn.CodeTexted(null)
        }

        account.signIn(APPLE_ID, PASSWORD)

        assertEquals(listOf("begin"), apple.asked)
        assertEquals(AppleMusicStep.Code(AppleMusicCodeSent.Texted(null)), step)
    }

    @Test
    fun aFailureReturnsToTheFormAndIsReported() {
        val failure = IOException()
        apple.onBegin = { throw failure }

        account.signIn(APPLE_ID, PASSWORD)

        assertEquals(AppleMusicStep.Form, step)
        assertEquals(listOf<Throwable>(failure), failed)
    }

    @Test
    fun signingOutIsSettledByWhatThePlayerStillHolds() {
        apple.holdsASession = true
        account.read(apple)

        account.signOut()

        assertFalse(account.signing.value.signedIn)
        assertEquals(listOf(false), settled)
        assertEquals(listOf("sign out"), apple.asked)
    }

    @Test
    fun nothingTheStateSaysHoldsTheAppleIdOrThePassword() {
        val seen = mutableListOf<String>()
        apple.onBegin = {
            seen += account.signing.value.toString()
            AppleMusicSignIn.CodeOnYourDevices
        }

        account.signIn(APPLE_ID, PASSWORD)
        seen += account.signing.value.toString()

        assertEquals(2, seen.size)
        assertTrue(seen.none { APPLE_ID in it || PASSWORD in it })
    }

    @Test
    fun aCodeIsSixFiguresHoweverItIsSpaced() {
        assertEquals("123456", appleMusicCodeIn(" 123 456 "))
        assertEquals("123456", appleMusicCodeIn("123-456"))
        assertNull(appleMusicCodeIn("12345"))
        assertNull(appleMusicCodeIn("1234567"))
        assertNull(appleMusicCodeIn("12345a"))
    }
}

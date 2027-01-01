package org.resonate.android

import android.app.Application
import android.os.Looper
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.resonate.android.nativecore.AppleMusicRefusal
import org.resonate.android.nativecore.AppleMusicSignIn
import org.resonate.android.nativecore.MobilePlayerInterface
import org.resonate.android.ui.settings.AppleMusicTyped
import org.resonate.android.ui.settings.AppleMusicViewModel
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

private const val APPLE_ID = "listener@example.com"
private const val PASSWORD = "not-a-real-one"

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], application = Application::class)
class AppleMusicViewModelTest {
    private class FakeApple : MobilePlayerInterface by nativeUnanswered() {
        val typed = mutableListOf<Pair<String, String>>()
        var cancelled = 0
        var answer: AppleMusicSignIn = AppleMusicSignIn.CodeOnYourDevices

        override fun appleMusicSignedIn(): Boolean = false

        override fun beginAppleMusicSignIn(appleId: String, password: String): AppleMusicSignIn {
            typed += appleId to password
            return answer
        }

        override fun cancelAppleMusicSignIn() {
            cancelled++
        }
    }

    private val apple = FakeApple()
    private val model =
        AppleMusicViewModel(
            AppleMusicAccount(
                CoroutineScope(Dispatchers.Unconfined),
                asking = { it(apple) },
                settled = {},
                failed = { throw it },
            ),
            MutableStateFlow(true),
            turnOnline = {},
        )

    private fun idle() = shadowOf(Looper.getMainLooper()).idle()

    private fun typeTheAccount() {
        idle()
        model.type { it.withAppleId(" $APPLE_ID ") }
        model.type { it.withPassword(PASSWORD) }
    }

    @Test
    fun thePasswordIsForgottenOnceTheCodeIsAwaited() {
        typeTheAccount()

        model.signIn()
        idle()

        assertEquals(listOf(APPLE_ID to PASSWORD), apple.typed)
        assertEquals("", model.typed.password)
    }

    @Test
    fun aRefusedPasswordIsForgottenAndTheAppleIdStaysToBeCorrected() {
        apple.answer = AppleMusicSignIn.Refused(AppleMusicRefusal.WRONG_PASSWORD, "Refused", codeStands = false)
        typeTheAccount()

        model.signIn()
        idle()

        assertEquals("", model.typed.password)
        assertEquals(" $APPLE_ID ", model.typed.appleId)

        model.type { it.withPassword(PASSWORD) }
        model.signIn()
        idle()

        assertEquals("", model.typed.password)
    }

    @Test
    fun leavingThePageCancelsTheAttemptAndForgetsEverythingTyped() {
        typeTheAccount()
        model.signIn()
        idle()

        model.onCleared()

        assertEquals("", model.typed.appleId + model.typed.password + model.typed.code)
        assertEquals(1, apple.cancelled)
    }

    @Test
    fun nothingIsSentUntilBothAreTypedAndNothingTypedIsSpoken() {
        val typed = AppleMusicTyped(APPLE_ID, PASSWORD, "123456")
        model.signIn()

        assertTrue(apple.typed.isEmpty())
        assertFalse(APPLE_ID in typed.toString() || PASSWORD in typed.toString() || "123456" in typed.toString())
        assertFalse(AppleMusicTyped(appleId = APPLE_ID).signsIn)
        assertTrue(typed.signsIn && typed.verifies)
    }
}

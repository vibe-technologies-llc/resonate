package org.resonate.android.ui.welcome

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.navigation3.runtime.rememberNavBackStack
import org.resonate.android.ui.Pages
import org.resonate.android.ui.components.LocalPageBottomPadding
import org.resonate.android.ui.components.StatusNotice
import org.resonate.android.ui.navigation.LocalNavigator
import org.resonate.android.ui.navigation.Navigator
import org.resonate.android.ui.navigation.Screen

@Composable
fun WelcomeHost(modifier: Modifier = Modifier) {
    val stack = rememberNavBackStack(Screen.Welcome)
    val navigator = remember(stack) { Navigator(listOf(stack), 0) }
    var footerHeight by remember { mutableIntStateOf(0) }
    val footer = with(LocalDensity.current) { footerHeight.toDp() }
    CompositionLocalProvider(LocalNavigator provides navigator) {
        Surface(
            color = MaterialTheme.colorScheme.surface,
            modifier =
                modifier.fillMaxSize().pointerInput(Unit) {
                    awaitPointerEventScope {
                        while (true) awaitPointerEvent()
                    }
                },
        ) {
            Box(Modifier.fillMaxSize()) {
                CompositionLocalProvider(LocalPageBottomPadding provides footer) {
                    Pages(navigator)
                }
                Column(
                    Modifier.align(Alignment.BottomCenter)
                        .onSizeChanged { footerHeight = it.height }
                        .navigationBarsPadding()
                ) {
                    StatusNotice()
                }
            }
        }
    }
}

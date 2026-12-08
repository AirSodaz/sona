package com.sona.android.app.ui.liquid

import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import android.view.Window
import android.view.WindowManager
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.window.DialogWindowProvider
import java.util.WeakHashMap

private object SecureWindowRegistry {
    private val refCounts = WeakHashMap<Window, Int>()

    fun acquire(window: Window) {
        val count = refCounts[window] ?: 0
        if (count == 0) {
            window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        }
        refCounts[window] = count + 1
    }

    fun release(window: Window) {
        val count = refCounts[window] ?: return
        if (count <= 1) {
            refCounts.remove(window)
            window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE)
        } else {
            refCounts[window] = count - 1
        }
    }
}

/**
 * Sets [WindowManager.LayoutParams.FLAG_SECURE] on both the host [Activity] window and any
 * enclosing [DialogWindowProvider] window while [enabled] is true, reference-counted per window.
 */
@Composable
internal fun SecureScreenFlagEffect(enabled: Boolean = true) {
    if (!enabled) return
    val view = LocalView.current
    val context = LocalContext.current
    DisposableEffect(view, context) {
        val dialogWindow = (view.parent as? DialogWindowProvider)?.window
        val activityWindow = context.findActivityWindow()
        val windows = listOfNotNull(dialogWindow, activityWindow).distinct()
        windows.forEach(SecureWindowRegistry::acquire)
        onDispose {
            windows.forEach(SecureWindowRegistry::release)
        }
    }
}

private tailrec fun Context.findActivityWindow(): Window? = when (this) {
    is Activity -> window
    is ContextWrapper -> baseContext.findActivityWindow()
    else -> null
}

package com.kashikume.feather.testapp

import android.content.Intent
import android.os.Bundle
import android.view.InputDevice
import android.view.MotionEvent
import android.view.WindowManager
import androidx.activity.OnBackPressedCallback
import androidx.activity.enableEdgeToEdge
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import com.google.androidgamesdk.GameActivity

/**
 * The test app's activity. GameActivity loads the Rust library named in the manifest
 * (`android.app.lib_name`) and runs its `android_main`; this class only sets up the window:
 * full screen, kept on, back leaving the app, and a mouse passed on as a mouse.
 */
class MainActivity : GameActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        hideSystemBars()

        // Back (button or gesture) ends the app: the Rust side ends its event loop (winit 0.30
        // doesn't on its own when the activity is destroyed), destroys the engine and ends the
        // process, and the activity finishes. Apps targeting Android 16+ get back only through
        // these callbacks, not as a key; and Android's default for the root activity would be
        // to move the app to the background instead.
        onBackPressedDispatcher.addCallback(
            this,
            object : OnBackPressedCallback(true) {
                override fun handleOnBackPressed() {
                    nativeRequestExit()
                    finish()
                }
            },
        )
    }

    /** In the Rust library (`android.rs`): asks the engine's event loop to end. */
    private external fun nativeRequestExit()

    // A mouse goes straight to the engine, and no further: winit (0.30) would make a touch of
    // every press, whatever the button, and drop the wheel and moves without a button. Presses
    // and drags come as touch events, the rest as generic ones.
    override fun dispatchTouchEvent(event: MotionEvent): Boolean =
        passMouse(event) || super.dispatchTouchEvent(event)

    override fun dispatchGenericMotionEvent(event: MotionEvent): Boolean =
        passMouse(event) || super.dispatchGenericMotionEvent(event)

    /** Passes [event] to the engine if it is a mouse's; returns whether it was. */
    private fun passMouse(event: MotionEvent): Boolean {
        if (!event.isFromSource(InputDevice.SOURCE_MOUSE)) {
            return false
        }
        nativeMouseEvent(
            event.actionMasked,
            event.buttonState,
            event.x,
            event.y,
            event.getAxisValue(MotionEvent.AXIS_HSCROLL),
            event.getAxisValue(MotionEvent.AXIS_VSCROLL),
        )
        return true
    }

    /** In the Rust library (`android.rs`): what a mouse did, for the engine. */
    private external fun nativeMouseEvent(
        action: Int,
        buttons: Int,
        x: Float,
        y: Float,
        scrollX: Float,
        scrollY: Float,
    )

    // The file picker's answer. Deprecated for `registerForActivityResult`, but that needs a
    // contract for every kind of dialog here, in every app.
    @Deprecated("Deprecated in Java")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        @Suppress("DEPRECATION")
        super.onActivityResult(requestCode, resultCode, data)
        nativeActivityResult(requestCode, resultCode, data)
    }

    /** In the Rust library (`android.rs`): what another activity answered, for the dialogs. */
    private external fun nativeActivityResult(requestCode: Int, resultCode: Int, data: Intent?)

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        // The bars come back with dialogs and notifications; hide them again.
        if (hasFocus) {
            hideSystemBars()
        }
    }

    /** Hides the status and navigation bars; a swipe from the edge shows them for a moment. */
    private fun hideSystemBars() {
        val controller = WindowCompat.getInsetsController(window, window.decorView)
        controller.systemBarsBehavior =
            WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        controller.hide(WindowInsetsCompat.Type.systemBars())
    }
}

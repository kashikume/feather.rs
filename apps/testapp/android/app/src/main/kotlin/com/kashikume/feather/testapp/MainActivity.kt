package com.kashikume.feather.testapp

import android.content.Intent
import android.content.res.Configuration
import android.os.Build
import android.os.Bundle
import android.view.InputDevice
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.RoundedCorner
import android.view.View
import android.view.ViewGroup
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
 * full screen, kept on, back leaving the app, and passes on what winit doesn't: a mouse as a
 * mouse, keys and the text typed with them or the on-screen keyboard, the window's insets, and a
 * new density, and being in a window.
 */
class MainActivity : GameActivity(), TextInputView.Listener {
    private lateinit var textInput: TextInputView

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        nativeMultiWindow(isInMultiWindowMode)
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        hideSystemBars()
        textInput = TextInputView(this, this)
        addContentView(textInput, ViewGroup.LayoutParams(1, 1))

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

    /** Where the surface the engine draws on is in the window; kept, not to make one per event. */
    private val surfaceLocation = IntArray(2)

    /**
     * Passes [event] to the engine if it is a mouse's; returns whether it was.
     *
     * The event has the window's pixels here, before any view got it, and the engine's begin at its
     * surface. The two differ in a window with a frame, as in DeX.
     */
    private fun passMouse(event: MotionEvent): Boolean {
        if (!event.isFromSource(InputDevice.SOURCE_MOUSE)) {
            return false
        }
        mSurfaceView.getLocationInWindow(surfaceLocation)
        nativeMouseEvent(
            event.actionMasked,
            event.buttonState,
            event.x - surfaceLocation[0],
            event.y - surfaceLocation[1],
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

    private val deadKeys = DeadKeys()

    // Keys go straight to the engine too: winit (0.30) loses what a dead key types when it doesn't
    // combine with the next one. The on-screen keyboard has had its chance to take the key before.
    // What the engine doesn't take (back, volume) goes on to Android.
    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        val characters = deadKeys.characters(event)
        val pressed = event.action == KeyEvent.ACTION_DOWN
        val taken = nativeKeyEvent(
            event.keyCode,
            pressed,
            event.repeatCount > 0,
            event.metaState,
            characters[0],
            characters[1],
        )
        return taken || super.dispatchKeyEvent(event)
    }

    /** In the Rust library (`android.rs`): a key, for the engine; returns whether it takes it. */
    private external fun nativeKeyEvent(
        code: Int,
        pressed: Boolean,
        repeat: Boolean,
        meta: Int,
        character1: Int,
        character2: Int,
    ): Boolean

    // Called by the engine, on the main thread: `feather::textinput`'s functions.
    @Suppress("unused")
    fun startTextInput(serial: Int, text: String, start: Int, end: Int, action: Int) =
        textInput.start(serial, text, start, end, action)

    @Suppress("unused")
    fun setTextInput(serial: Int, text: String, start: Int, end: Int) =
        textInput.set(serial, text, start, end)

    @Suppress("unused")
    fun stopTextInput() = textInput.stop()

    // What the user does with the on-screen keyboard, in the Rust library (`android.rs`).
    override fun onTextEdited(
        serial: Int,
        text: CharArray,
        selectionStart: Int,
        selectionEnd: Int,
        composingStart: Int,
        composingEnd: Int,
    ) = nativeTextEdited(
        serial,
        text,
        selectionStart,
        selectionEnd,
        composingStart,
        composingEnd,
    )

    override fun onTextAction(serial: Int) = nativeTextAction(serial)

    override fun onKeyboardClosed(serial: Int) = nativeKeyboardClosed(serial)

    private external fun nativeTextEdited(
        serial: Int,
        text: CharArray,
        selectionStart: Int,
        selectionEnd: Int,
        composingStart: Int,
        composingEnd: Int,
    )

    private external fun nativeTextAction(serial: Int)

    private external fun nativeKeyboardClosed(serial: Int)

    /** In the Rust library (`android.rs`): how much of the window's bottom the keyboard covers. */
    private external fun nativeKeyboardArea(height: Int)

    // GameActivity listens for the insets of its surface's view, and needs them too: they are only
    // looked at here, then go on to it. Called whenever they change, also when the phone is turned
    // from one landscape side to the other, which changes neither the window's size nor anything
    // winit tells of.
    override fun onApplyWindowInsets(view: View, insets: WindowInsetsCompat): WindowInsetsCompat {
        passInsets(insets)
        nativeKeyboardArea(insets.getInsets(WindowInsetsCompat.Type.ime()).bottom)
        textInput.keyboardVisible(insets.isVisible(WindowInsetsCompat.Type.ime()))
        return super.onApplyWindowInsets(view, insets)
    }

    /** Passes to the engine what covers the window's edges and corners. */
    private fun passInsets(insets: WindowInsetsCompat) {
        // The larger of the two on each edge; bars that are hidden don't count.
        val edges = insets.getInsets(
            WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout(),
        )
        nativeWindowInsets(
            edges.left,
            edges.top,
            edges.right,
            edges.bottom,
            cornerRadius(insets, RoundedCorner.POSITION_TOP_LEFT),
            cornerRadius(insets, RoundedCorner.POSITION_TOP_RIGHT),
            cornerRadius(insets, RoundedCorner.POSITION_BOTTOM_RIGHT),
            cornerRadius(insets, RoundedCorner.POSITION_BOTTOM_LEFT),
        )
    }

    /**
     * The radius of a corner of the window (`RoundedCorner.POSITION_*`) in pixels; 0 if it is
     * square, and before Android 12, which doesn't tell.
     */
    private fun cornerRadius(insets: WindowInsetsCompat, position: Int): Int {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) {
            return 0
        }
        return insets.toWindowInsets()?.getRoundedCorner(position)?.radius ?: 0
    }

    /** In the Rust library (`android.rs`): what covers the window's edges and corners, in pixels. */
    private external fun nativeWindowInsets(
        left: Int,
        top: Int,
        right: Int,
        bottom: Int,
        topLeftRadius: Int,
        topRightRadius: Int,
        bottomRightRadius: Int,
        bottomLeftRadius: Int,
    )

    // The native side goes on seeing the density the activity was created with: it reads it from the
    // asset manager of that time.
    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        nativeDensity(newConfig.densityDpi)
    }

    /** In the Rust library (`android.rs`): the screen's density, for the engine's scale factor. */
    private external fun nativeDensity(dpi: Int)

    override fun onMultiWindowModeChanged(isInMultiWindowMode: Boolean, newConfig: Configuration) {
        super.onMultiWindowModeChanged(isInMultiWindowMode, newConfig)
        nativeMultiWindow(isInMultiWindowMode)
    }

    /**
     * In the Rust library (`android.rs`): whether the app shares the screen, in a window as in DeX or
     * in a split screen.
     */
    private external fun nativeMultiWindow(on: Boolean)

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

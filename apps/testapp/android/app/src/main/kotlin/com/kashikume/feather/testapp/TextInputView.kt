package com.kashikume.feather.testapp

import android.annotation.SuppressLint
import android.content.Context
import android.text.Editable
import android.text.InputType
import android.text.Selection
import android.text.SpannableStringBuilder
import android.text.TextUtils
import android.view.KeyCharacterMap
import android.view.KeyEvent
import android.view.View
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.ExtractedText
import android.view.inputmethod.ExtractedTextRequest
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputMethodManager

/**
 * The on-screen keyboard's side of the engine's text input (`feather::textinput`): an invisible view
 * that has the focus while the user types, with a copy of the app's text for the keyboard to edit.
 * The same in every app but for its package; see doc/android.md, *Text input*.
 *
 * Every text from the engine has a number (`serial`), and every edit goes back with the number of the
 * text it was made in, so that the engine can leave out edits of a text the app has replaced since.
 *
 * Everything here runs on the main thread.
 */
@SuppressLint("ViewConstructor")
class TextInputView(context: Context, private val listener: Listener) : View(context) {
    /** Hears what the user does with the on-screen keyboard. */
    interface Listener {
        /** The text changed: all of it, with its selection and composing region (-1 for none). */
        fun onTextEdited(
            serial: Int,
            text: CharArray,
            selectionStart: Int,
            selectionEnd: Int,
            composingStart: Int,
            composingEnd: Int,
        )

        fun onTextAction(serial: Int)

        fun onKeyboardClosed(serial: Int)
    }

    private val keyboard = context.getSystemService(InputMethodManager::class.java)

    /** Whether the user is typing, between `start` and `stop`. */
    private var active = false
    private var serial = 0
    private var text: Editable = SpannableStringBuilder()
    private var action = EditorInfo.IME_ACTION_DONE

    /** The one in use: Android may still call one from before. */
    private var connection: Connection? = null

    /** Whether the keyboard is to be there: not once the user hid it. */
    private var wanted = false

    /** Whether the keyboard has been seen since `start`, and whether it is there now. */
    private var seen = false
    private var visible = false

    /** What had the focus before. */
    private var focusedBefore: View? = null

    private val checkClosed = Runnable {
        if (active && seen && !visible && hasWindowFocus()) {
            seen = false
            wanted = false
            listener.onKeyboardClosed(serial)
        }
    }

    init {
        importantForAutofill = IMPORTANT_FOR_AUTOFILL_NO
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
    }

    /** Begins typing in [newText], or goes over to it, and shows the keyboard. */
    fun start(newSerial: Int, newText: String, start: Int, end: Int, newAction: Int) {
        if (!active) {
            focusedBefore = rootView.findFocus()
        }
        active = true
        action = newAction
        wanted = true
        seen = false
        replace(newSerial, newText, start, end)
        isFocusable = true
        isFocusableInTouchMode = true
        requestFocus()
        keyboard.restartInput(this)
        show()
    }

    /** The app changed the text or the selection. */
    fun set(newSerial: Int, newText: String, start: Int, end: Int) {
        if (!active) {
            return
        }
        if (TextUtils.equals(text, newText)) {
            // Only the cursor moved, as after a tap in a text field.
            serial = newSerial
            BaseInputConnection.removeComposingSpans(text)
            Selection.setSelection(text, start, end)
            tellSelection()
        } else {
            replace(newSerial, newText, start, end)
            keyboard.restartInput(this)
        }
    }

    /** Ends typing and hides the keyboard. */
    fun stop() {
        if (!active) {
            return
        }
        active = false
        wanted = false
        connection = null
        removeCallbacks(checkClosed)
        keyboard.hideSoftInputFromWindow(windowToken, 0)
        isFocusable = false
        focusedBefore?.requestFocus()
        focusedBefore = null
    }

    /** The window's insets say whether the keyboard is there. */
    fun keyboardVisible(isVisible: Boolean) {
        if (visible == isVisible) {
            return
        }
        visible = isVisible
        removeCallbacks(checkClosed)
        if (isVisible) {
            seen = active
        } else {
            // It may be on its way back, when the app stopped and started in one go.
            postDelayed(checkClosed, CLOSED_DELAY)
        }
    }

    override fun onWindowFocusChanged(hasWindowFocus: Boolean) {
        super.onWindowFocusChanged(hasWindowFocus)
        if (!hasWindowFocus) {
            // The keyboard goes with the window's focus, and is told to have gone only when the window
            // is back: that isn't the user closing it.
            seen = false
        } else if (active) {
            // Back from the background, a dialog or the notifications. GameActivity's surface may have
            // taken the focus meanwhile. Posted, as the keyboard learns of the window's focus only after
            // this call.
            post {
                if (active) {
                    requestFocus()
                    show()
                }
            }
        }
    }

    private fun show() {
        if (active && wanted) {
            keyboard.showSoftInput(this, 0)
        }
    }

    private fun replace(newSerial: Int, newText: String, start: Int, end: Int) {
        serial = newSerial
        text = SpannableStringBuilder(newText)
        Selection.setSelection(text, start, end)
    }

    private fun tellSelection() {
        keyboard.updateSelection(
            this,
            Selection.getSelectionStart(text),
            Selection.getSelectionEnd(text),
            BaseInputConnection.getComposingSpanStart(text),
            BaseInputConnection.getComposingSpanEnd(text),
        )
    }

    override fun onCheckIsTextEditor(): Boolean = active

    override fun onCreateInputConnection(info: EditorInfo): InputConnection? {
        if (!active) {
            return null
        }
        info.inputType = InputType.TYPE_CLASS_TEXT
        // Without these, landscape may bring up an editor over the whole screen.
        info.imeOptions =
            action or EditorInfo.IME_FLAG_NO_FULLSCREEN or EditorInfo.IME_FLAG_NO_EXTRACT_UI
        info.initialSelStart = Selection.getSelectionStart(text)
        info.initialSelEnd = Selection.getSelectionEnd(text)
        info.setInitialSurroundingText(text)
        // A keyboard that begins anew composes nothing yet.
        val composed = BaseInputConnection.getComposingSpanStart(text) >= 0
        BaseInputConnection.removeComposingSpans(text)
        val created = Connection()
        info.initialCapsMode = created.getCursorCapsMode(info.inputType)
        connection = created
        if (composed) {
            created.report()
        }
        return created
    }

    /**
     * What the keyboard talks to. Android's class does the editing; this tells of it, once for all the
     * changes the keyboard makes together (a batch).
     */
    private inner class Connection : BaseInputConnection(this, true) {
        private var batches = 0

        /** None once another connection has taken over: nothing is changed then. */
        override fun getEditable(): Editable? =
            if (connection == null || connection === this) text else null

        override fun beginBatchEdit(): Boolean {
            batches++
            return true
        }

        override fun endBatchEdit(): Boolean {
            if (batches > 0 && --batches == 0) {
                report()
            }
            return batches > 0
        }

        fun report() {
            if (!active || connection !== this) {
                return
            }
            listener.onTextEdited(
                serial,
                CharArray(text.length).also { TextUtils.getChars(text, 0, text.length, it, 0) },
                Selection.getSelectionStart(text),
                Selection.getSelectionEnd(text),
                getComposingSpanStart(text),
                getComposingSpanEnd(text),
            )
            tellSelection()
        }

        /** Runs [edit] as a batch: not everything in Android's class is one. */
        private inline fun batch(edit: () -> Boolean): Boolean {
            beginBatchEdit()
            try {
                return edit()
            } finally {
                endBatchEdit()
            }
        }

        override fun setSelection(start: Int, end: Int): Boolean =
            batch { super.setSelection(start, end) }

        override fun commitText(newText: CharSequence?, newCursorPosition: Int): Boolean {
            // Enter, as some keyboards send it.
            if (newText?.toString() == "\n") {
                return act()
            }
            return super.commitText(singleLine(newText), newCursorPosition)
        }

        override fun setComposingText(newText: CharSequence?, newCursorPosition: Int): Boolean =
            super.setComposingText(singleLine(newText), newCursorPosition)

        /** The keyboard's clipboard may have texts of several lines. */
        private fun singleLine(newText: CharSequence?): CharSequence? =
            if (newText != null && newText.any { it == '\n' || it == '\r' }) {
                newText.toString().replace(Regex("[\r\n]+"), " ")
            } else {
                newText
            }

        override fun performEditorAction(actionCode: Int): Boolean = act()

        private fun act(): Boolean {
            if (active && connection === this) {
                listener.onTextAction(serial)
            }
            return true
        }

        // Some keyboards read the text and the cursor this way.
        override fun getExtractedText(request: ExtractedTextRequest?, flags: Int): ExtractedText =
            ExtractedText().also {
                it.text = text.toString()
                it.partialStartOffset = -1
                it.partialEndOffset = -1
                it.selectionStart = Selection.getSelectionStart(text)
                it.selectionEnd = Selection.getSelectionEnd(text)
                it.flags = ExtractedText.FLAG_SINGLE_LINE
            }

        /**
         * The keyboard sends a key instead of an edit. What changes the text is done here, as with its
         * edits; other keys go the way of a physical keyboard's, through the activity.
         */
        override fun sendKeyEvent(event: KeyEvent): Boolean {
            val character = event.unicodeChar
            val edit: () -> Boolean = when {
                event.keyCode == KeyEvent.KEYCODE_DEL -> ({ delete(1, 0) })
                event.keyCode == KeyEvent.KEYCODE_FORWARD_DEL -> ({ delete(0, 1) })
                event.keyCode == KeyEvent.KEYCODE_ENTER ||
                    event.keyCode == KeyEvent.KEYCODE_NUMPAD_ENTER -> ::act
                character >= ' '.code -> ({ commitText(String(Character.toChars(character)), 1) })
                else -> return super.sendKeyEvent(event)
            }
            return event.action != KeyEvent.ACTION_DOWN || edit()
        }

        /** Deletes the selection, or else characters around the cursor. */
        private fun delete(before: Int, after: Int): Boolean {
            val content = editable ?: return false
            val a = Selection.getSelectionStart(content)
            val b = Selection.getSelectionEnd(content)
            return batch {
                finishComposingText()
                if (a != b) {
                    content.delete(minOf(a, b), maxOf(a, b))
                    true
                } else {
                    deleteSurroundingTextInCodePoints(before, after)
                }
            }
        }
    }

    private companion object {
        /** In milliseconds. */
        const val CLOSED_DELAY = 200L
    }
}

/**
 * The characters physical keys type, with dead keys: an accent waits for the next key, and if the two
 * don't combine, both are typed.
 */
class DeadKeys {
    /** The accent that waits; 0 for none. */
    private var accent = 0

    /** What [event] types: up to two code points, 0 for none. */
    fun characters(event: KeyEvent): IntArray {
        if (event.action != KeyEvent.ACTION_DOWN || KeyEvent.isModifierKey(event.keyCode)) {
            return intArrayOf(0, 0)
        }
        // Alt with a letter is a shortcut, and leaves no accent behind; AltGr is the right Alt.
        val shortcut = event.isAltPressed && event.metaState and KeyEvent.META_ALT_RIGHT_ON == 0
        val typed = if (shortcut) 0 else event.unicodeChar
        val before = accent
        if (typed and KeyCharacterMap.COMBINING_ACCENT != 0) {
            if (event.repeatCount > 0) {
                return intArrayOf(0, 0)
            }
            accent = typed and KeyCharacterMap.COMBINING_ACCENT_MASK
            return intArrayOf(alone(before), 0)
        }
        accent = 0
        if (before == 0 || typed == 0) {
            return intArrayOf(typed, 0)
        }
        val combined = KeyCharacterMap.getDeadChar(before, typed)
        return if (combined != 0) intArrayOf(combined, 0) else intArrayOf(alone(before), typed)
    }

    /** An accent as a character of its own. */
    private fun alone(accent: Int): Int =
        if (accent == 0) 0 else KeyCharacterMap.getDeadChar(accent, ' '.code).takeIf { it != 0 } ?: accent
}

package app.hush

import android.inputmethodservice.InputMethodService
import android.view.Gravity
import android.view.View
import android.view.inputmethod.InputMethodManager
import android.widget.Button
import android.widget.HorizontalScrollView
import android.widget.LinearLayout
import android.widget.TextView
import uniffi.hush_ffi.HushReader

/**
 * A clips-only keyboard: a strip of your recent text clips. Tap one to type it into the focused field. It has
 * no letter keys, so switch back to your normal keyboard with the globe button.
 *
 * It reads clips through a read-only [HushReader] (no networking), so it works whether or not Hush is open.
 * Only clips whose text is already on this device are offered: the keyboard never fetches from other devices.
 */
class HushInputMethod : InputMethodService() {
    private var reader: HushReader? = null
    private lateinit var strip: LinearLayout
    private lateinit var status: TextView

    override fun onCreateInputView(): View {
        val dp = resources.displayMetrics.density
        val root = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL; setPadding((8 * dp).toInt(), (6 * dp).toInt(), (8 * dp).toInt(), (6 * dp).toInt()) }
        val bar = LinearLayout(this).apply { gravity = Gravity.CENTER_VERTICAL }
        val globe = Button(this).apply {
            text = getString(R.string.ime_switch)
            setOnClickListener {
                if (Build_VERSION_OK) switchToPreviousInputMethod() else (getSystemService(INPUT_METHOD_SERVICE) as InputMethodManager).showInputMethodPicker()
            }
        }
        status = TextView(this).apply { textSize = 13f }
        bar.addView(globe)
        bar.addView(status, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply { marginStart = (12 * dp).toInt() })
        strip = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        val scroll = HorizontalScrollView(this).apply { addView(strip); isHorizontalScrollBarEnabled = false }
        root.addView(bar)
        root.addView(scroll)
        return root
    }

    override fun onStartInputView(info: android.view.inputmethod.EditorInfo?, restarting: Boolean) {
        super.onStartInputView(info, restarting)
        // Never offer clips into password fields: those are for the Autofill service.
        val v = (info?.inputType ?: 0) and android.text.InputType.TYPE_MASK_VARIATION
        val cls = (info?.inputType ?: 0) and android.text.InputType.TYPE_MASK_CLASS
        val isPassword = cls == android.text.InputType.TYPE_CLASS_TEXT && (v == android.text.InputType.TYPE_TEXT_VARIATION_PASSWORD || v == android.text.InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD || v == android.text.InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD)
        strip.removeAllViews()
        if (isPassword) { status.text = getString(R.string.ime_password); return }
        // Nothing from the clip history while the phone is locked, such as a reply field on the lock screen (L21).
        if ((getSystemService(KEYGUARD_SERVICE) as android.app.KeyguardManager).isKeyguardLocked) { status.text = getString(R.string.ime_locked); return }
        try {
            reader?.close()
            val r = HushReader.openWrapped((application as HushApplication).engineDir.path, AndroidKeyWrapper())
            reader = r
            val clips = r.clipList(12u).filter { it.mime.startsWith("text/") && it.cached }
            status.text = if (clips.isEmpty()) getString(R.string.ime_none) else getString(R.string.ime_tap)
            for (c in clips) {
                val text = try { r.clipText(c.id) } catch (_: Exception) { null } ?: continue
                val chip = Button(this).apply {
                    // A secret is labelled, never shown (L28).
                    this.text = if (c.secret) getString(R.string.ime_secret) else (c.snippet ?: text).replace('\n', ' ').take(28)
                    isAllCaps = false
                    setOnClickListener { currentInputConnection?.commitText(text, 1) }
                }
                strip.addView(chip)
            }
        } catch (e: Exception) {
            status.text = getString(R.string.ime_setup)
        }
    }

    override fun onDestroy() { reader?.close(); super.onDestroy() }

    private companion object { val Build_VERSION_OK = android.os.Build.VERSION.SDK_INT >= 28 }
}

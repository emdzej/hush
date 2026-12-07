package app.hush

import android.app.assist.AssistStructure
import android.os.Build
import android.text.InputType
import android.view.View
import android.view.autofill.AutofillId

/** What an Autofill request asks for: the username and password fields, and where the form lives. */
data class ParsedForm(
    val username: AutofillId?, val password: AutofillId?, val webDomain: String?, val packageName: String?, val otp: AutofillId? = null,
    /** What the user typed (a save request carries it; a fill request does not). */
    val usernameValue: String? = null, val passwordValue: String? = null,
    /** The activity class the form lives in. */
    val activity: String? = null,
) {
    val hasCredentials get() = password != null || username != null || otp != null
}

object FieldParser {
    private class Field(val id: AutofillId, val isPassword: Boolean, val isUser: Boolean, val isOtp: Boolean = false, val value: String? = null, val domain: String? = null)

    /**
     * Browsers whose reported web domain is believed (M6). Any other app can put any domain on its views, so for
     * those the form is matched by the app's package instead.
     */
    val browsers = setOf(
        "com.android.chrome", "com.chrome.beta", "com.chrome.dev", "com.chrome.canary", "org.chromium.chrome",
        "org.mozilla.firefox", "org.mozilla.firefox_beta", "org.mozilla.fenix", "org.mozilla.focus", "org.mozilla.klar",
        "com.brave.browser", "com.microsoft.emmx", "com.sec.android.app.sbrowser", "com.opera.browser", "com.opera.mini.native",
        "com.duckduckgo.mobile.android", "com.vivaldi.browser", "com.kiwibrowser.browser", "org.torproject.torbrowser",
        "com.ecosia.android", "app.vanadium.browser", "org.bromite.bromite",
    )
    private val otpHints = setOf("smsOTPCode", "2faAppOTPCode", "emailOTPCode", "oneTimeCode", "android.hint.smsOtpCode")

    fun parse(structure: AssistStructure): ParsedForm {
        val fields = mutableListOf<Field>()
        var domain: String? = null
        var pkg: String? = null
        // Each field takes the web domain of its own frame: the nearest node above it (or itself) that has one (M21).
        fun walk(n: AssistStructure.ViewNode, frame: String?) {
            val here = n.webDomain?.takeIf { it.isNotBlank() } ?: frame
            val id = n.autofillId
            // A field the app marked "not important for autofill" is left alone: nothing is offered or saved for it.
            val excluded = Build.VERSION.SDK_INT >= 28 && n.importantForAutofill == View.IMPORTANT_FOR_AUTOFILL_NO
            if (id != null && !excluded && n.autofillType == View.AUTOFILL_TYPE_TEXT) {
                val hints = n.autofillHints?.toList().orEmpty()
                val v = n.inputType and InputType.TYPE_MASK_VARIATION
                val cls = n.inputType and InputType.TYPE_MASK_CLASS
                val isPw = View.AUTOFILL_HINT_PASSWORD in hints ||
                    (cls == InputType.TYPE_CLASS_TEXT && (v == InputType.TYPE_TEXT_VARIATION_PASSWORD || v == InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD || v == InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD)) ||
                    n.htmlInfo?.attributes?.any { it.first == "type" && it.second == "password" } == true
                val isUser = View.AUTOFILL_HINT_USERNAME in hints || View.AUTOFILL_HINT_EMAIL_ADDRESS in hints ||
                    n.htmlInfo?.attributes?.any { it.first == "autocomplete" && it.second.contains("username") } == true
                val isOtp = hints.any { it in otpHints }
                val typed = n.autofillValue?.takeIf { it.isText }?.textValue?.toString()
                if (isPw || isUser || isOtp || cls == InputType.TYPE_CLASS_TEXT) fields += Field(id, isPw, isUser, isOtp, typed, here)
            }
            for (i in 0 until n.childCount) walk(n.getChildAt(i), here)
        }
        for (i in 0 until structure.windowNodeCount) {
            val w = structure.getWindowNodeAt(i)
            if (pkg == null) pkg = w.title?.toString()?.substringBefore('/')
            walk(w.rootViewNode, null)
        }
        val otp = fields.firstOrNull { it.isOtp }
        val pw = fields.firstOrNull { it.isPassword && !it.isOtp }
        // The username is a hinted field, else the text field just before the password field.
        val user = fields.firstOrNull { it.isUser && !it.isPassword && !it.isOtp }
            ?: pw?.let { p -> fields.takeWhile { it !== p }.lastOrNull { !it.isPassword && !it.isOtp } }
        val app = structure.activityComponent?.packageName ?: pkg
        // The site is the one the password field (or else the user or code field) sits in, and only a browser's word
        // for it counts.
        domain = (pw ?: user ?: otp)?.domain
        val trusted = domain.takeIf { app != null && app in browsers }
        return ParsedForm(user?.id, pw?.id, trusted, app, otp?.id, user?.value, pw?.value, structure.activityComponent?.className)
    }
}

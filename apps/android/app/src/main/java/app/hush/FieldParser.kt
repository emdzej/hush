package app.hush

import android.app.assist.AssistStructure
import android.text.InputType
import android.view.View
import android.view.autofill.AutofillId

/** What an Autofill request asks for: the username and password fields, and where the form lives. */
data class ParsedForm(val username: AutofillId?, val password: AutofillId?, val webDomain: String?, val packageName: String?) {
    val hasCredentials get() = password != null || username != null
}

object FieldParser {
    private class Field(val id: AutofillId, val isPassword: Boolean, val isUser: Boolean)

    fun parse(structure: AssistStructure): ParsedForm {
        val fields = mutableListOf<Field>()
        var domain: String? = null
        var pkg: String? = null
        fun walk(n: AssistStructure.ViewNode) {
            if (domain == null) domain = n.webDomain?.takeIf { it.isNotBlank() }
            val id = n.autofillId
            if (id != null && n.autofillType == View.AUTOFILL_TYPE_TEXT) {
                val hints = n.autofillHints?.toList().orEmpty()
                val v = n.inputType and InputType.TYPE_MASK_VARIATION
                val cls = n.inputType and InputType.TYPE_MASK_CLASS
                val isPw = View.AUTOFILL_HINT_PASSWORD in hints ||
                    (cls == InputType.TYPE_CLASS_TEXT && (v == InputType.TYPE_TEXT_VARIATION_PASSWORD || v == InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD || v == InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD)) ||
                    n.htmlInfo?.attributes?.any { it.first == "type" && it.second == "password" } == true
                val isUser = View.AUTOFILL_HINT_USERNAME in hints || View.AUTOFILL_HINT_EMAIL_ADDRESS in hints ||
                    n.htmlInfo?.attributes?.any { it.first == "autocomplete" && it.second.contains("username") } == true
                if (isPw || isUser || cls == InputType.TYPE_CLASS_TEXT) fields += Field(id, isPw, isUser)
            }
            for (i in 0 until n.childCount) walk(n.getChildAt(i))
        }
        for (i in 0 until structure.windowNodeCount) {
            val w = structure.getWindowNodeAt(i)
            if (pkg == null) pkg = w.title?.toString()?.substringBefore('/')
            walk(w.rootViewNode)
        }
        val pw = fields.firstOrNull { it.isPassword }
        // The username is a hinted field, else the text field just before the password field.
        val user = fields.firstOrNull { it.isUser && !it.isPassword }
            ?: pw?.let { p -> fields.takeWhile { it !== p }.lastOrNull { !it.isPassword } }
        return ParsedForm(user?.id, pw?.id, domain, structure.activityComponent?.packageName ?: pkg)
    }
}

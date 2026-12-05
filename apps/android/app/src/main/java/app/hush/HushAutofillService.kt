package app.hush

import android.app.PendingIntent
import android.content.Intent
import android.os.Build
import android.os.CancellationSignal
import android.os.Handler
import android.os.Looper
import android.service.autofill.*
import android.view.autofill.AutofillId
import android.widget.RemoteViews
import android.widget.Toast

/**
 * Offers Hush credentials to forms in other apps and browsers.
 *
 * It never fills anything by itself: a request is answered with one "authentication required" entry. Choosing it
 * opens [AutofillAuthActivity], which asks for the device lock (when one is set), lists the credentials and
 * returns only the one the user picks. Nothing secret is read until then.
 */
class HushAutofillService : AutofillService() {
    override fun onFillRequest(request: FillRequest, cancellationSignal: CancellationSignal, callback: FillCallback) {
        val structure = request.fillContexts.lastOrNull()?.structure ?: return callback.onSuccess(null)
        val form = FieldParser.parse(structure)
        if (!form.hasCredentials) return callback.onSuccess(null)
        // Do not offer Hush inside Hush itself (its own test form excepted).
        if (isOwnForm(form)) return callback.onSuccess(null)

        val ids = listOfNotNull(form.username, form.password, form.otp).toTypedArray<AutofillId>()
        val intent = Intent(this, AutofillAuthActivity::class.java)
            .putExtra(AutofillAuthActivity.EXTRA_USER, form.username)
            .putExtra(AutofillAuthActivity.EXTRA_PASSWORD, form.password)
            .putExtra(AutofillAuthActivity.EXTRA_OTP, form.otp)
            .putExtra(AutofillAuthActivity.EXTRA_DOMAIN, form.webDomain)
            .putExtra(AutofillAuthActivity.EXTRA_PACKAGE, form.packageName)
        // Mutable: the framework adds the extras Autofill needs to the intent.
        val flags = PendingIntent.FLAG_CANCEL_CURRENT or (if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0)
        val sender = PendingIntent.getActivity(this, 1001, intent, flags).intentSender
        val presentation = RemoteViews(packageName, R.layout.autofill_item).apply { setTextViewText(android.R.id.text1, getString(R.string.af_choose)) }
        @Suppress("DEPRECATION")
        val response = FillResponse.Builder().setAuthentication(ids, sender, presentation)
        // Also for sites Hush has no login for: after the form is submitted the system offers "Save to Hush".
        form.password?.let { pw ->
            val type = SaveInfo.SAVE_DATA_TYPE_PASSWORD or (if (form.username != null) SaveInfo.SAVE_DATA_TYPE_USERNAME else 0)
            val save = SaveInfo.Builder(type, arrayOf(pw))
                .setFlags(SaveInfo.FLAG_SAVE_ON_ALL_VIEWS_INVISIBLE) // single-page apps hide the form instead of leaving
                .setDescription(getString(R.string.af_save))
            form.username?.let { save.setOptionalIds(arrayOf(it)) }
            response.setSaveInfo(save.build())
        }
        callback.onSuccess(response.build())
    }

    private fun isOwnForm(form: ParsedForm) = form.packageName == packageName && form.activity != "app.hush.FillTargetActivity"

    override fun onSaveRequest(request: SaveRequest, callback: SaveCallback) {
        // The last context holds what was typed; a username given on an earlier step of a multi-step form still counts.
        val forms = request.fillContexts.mapNotNull { it.structure }.map { FieldParser.parse(it) }.asReversed()
        val form = forms.firstOrNull() ?: return callback.onSuccess()
        val password = forms.firstNotNullOfOrNull { it.passwordValue?.takeIf { v -> v.isNotEmpty() } }
        val username = forms.firstNotNullOfOrNull { it.usernameValue?.takeIf { v -> v.isNotEmpty() } }.orEmpty()
        if (password == null || isOwnForm(form)) return callback.onSuccess()
        val domain = form.webDomain
        val pkg = form.packageName
        val service = domain ?: pkg?.let { "android://$it" } ?: return callback.onSuccess()
        val title = if (domain != null) Fmt.host(domain) else appLabel(pkg)
        // Starting the engine opens the database: off the main thread. The system's own sheet already asked.
        Thread {
            try {
                val outcome = LoginSaver.save(application as HushApplication, service, title, username, password, holdMs = 20_000)
                callback.onSuccess()
                toast(when (outcome) { LoginSaver.Outcome.NEW -> R.string.af_saved; LoginSaver.Outcome.UPDATED -> R.string.af_updated; LoginSaver.Outcome.UNCHANGED -> null })
            } catch (e: Exception) {
                callback.onFailure(e.message ?: getString(R.string.af_save_failed))
            }
        }.start()
    }

    private fun appLabel(pkg: String?): String = try {
        val pm = packageManager
        pm.getApplicationLabel(pm.getApplicationInfo(pkg ?: "", 0)).toString()
    } catch (_: Exception) { pkg.orEmpty() }

    private fun toast(id: Int?) {
        if (id != null) Handler(Looper.getMainLooper()).post { Toast.makeText(this, id, Toast.LENGTH_SHORT).show() }
    }
}

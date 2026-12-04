package app.hush

import android.app.PendingIntent
import android.content.Intent
import android.os.Build
import android.os.CancellationSignal
import android.service.autofill.*
import android.view.autofill.AutofillId
import android.widget.RemoteViews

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
        // Do not offer Hush inside Hush itself.
        if (form.packageName == packageName) return callback.onSuccess(null)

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
        val response = FillResponse.Builder().setAuthentication(ids, sender, presentation).build()
        callback.onSuccess(response)
    }

    override fun onSaveRequest(request: SaveRequest, callback: SaveCallback) {
        // Hush does not save from other apps: add or import passwords inside Hush.
        callback.onSuccess()
    }
}

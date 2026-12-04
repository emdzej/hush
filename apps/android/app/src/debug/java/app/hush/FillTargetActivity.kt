package app.hush

import android.app.Activity
import android.os.Bundle

/** A plain login form (debug builds only) used by the Autofill test. */
class FillTargetActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.activity_fill_target)
    }
}

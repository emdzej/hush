package app.hush

/**
 * Saving the login a user typed into another app or a site (the system's "Save password" sheet, answered by
 * [HushAutofillService.onSaveRequest]). The decision is the same as on the Apple platforms: a new site and user name is
 * added, a changed password for a known one replaces the old, the same password changes nothing.
 */
object LoginSaver {
    data class Ref(val id: String, val url: String, val username: String)

    sealed interface Decision {
        object New : Decision
        data class Update(val id: String) : Decision
        object Unchanged : Decision
    }

    /** [logins]: the vault's logins (not Wi-Fi networks); [passwordOf] reads one's password when it is needed. */
    fun decide(logins: List<Ref>, service: String, username: String, password: String, passwordOf: (String) -> String?): Decision {
        val match = logins.firstOrNull { Fmt.matches(it.url, service) && it.username == username } ?: return Decision.New
        return if (passwordOf(match.id) == password) Decision.Unchanged else Decision.Update(match.id)
    }

    /** The URL to store for a service: a bare domain becomes https://domain; `android://package` stays as it is. */
    fun url(service: String): String = if ("://" in service) service else "https://$service"

    /** What a save did, for the message the user sees. */
    enum class Outcome { NEW, UPDATED, UNCHANGED }

    /**
     * Writes the login through the engine (starting it if the app is not open; blocking, so call off the main thread).
     * The engine is kept for [holdMs] afterwards so a connected device gets the change; there is no background sync.
     */
    fun save(app: HushApplication, service: String, title: String, username: String, password: String, holdMs: Long = 0): Outcome {
        val h = app.acquire(app.defaultDeviceName())
        try {
            if (!h.status().initialized) throw IllegalStateException(app.getString(R.string.af_not_set_up))
            val logins = h.vaultList().filter { !it.wifi }.map { Ref(it.id, it.url, it.username) }
            return when (val d = decide(logins, service, username, password) { id -> runCatching { h.vaultGet(id).password }.getOrNull() }) {
                Decision.New -> { h.vaultPut(null, title, url(service), username, password, "", "", emptyList()); Outcome.NEW }
                is Decision.Update -> {
                    val e = h.vaultGet(d.id)
                    h.vaultPut(d.id, e.title, e.url, e.username, password, e.notes, e.otp, e.fields)
                    Outcome.UPDATED
                }
                Decision.Unchanged -> Outcome.UNCHANGED
            }
        } finally {
            if (holdMs > 0) Thread.sleep(holdMs)
            app.release()
        }
    }
}

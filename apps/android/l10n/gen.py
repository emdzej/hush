#!/usr/bin/env python3
"""Writes app/src/main/res/values/strings.xml and values-pl/strings.xml.

English is the source. Polish comes from ../../l10n/pl.json (keyed by the English text, shared with the
other apps) unless an explicit Polish text is given here. Run from anywhere; no arguments."""
import json, os, sys
from xml.sax.saxutils import escape

here = os.path.dirname(os.path.abspath(__file__))
res = os.path.join(here, "..", "app", "src", "main", "res")
pl = json.load(open(os.path.join(here, "..", "..", "l10n", "pl.json"), encoding="utf-8"))

# (key, English, Polish or None = look up pl.json by the English text)
S = [
 ("tab_clips", "Clips", None), ("tab_passwords", "Passwords", None), ("tab_devices", "Devices", None), ("tab_settings", "Settings", None),
 ("ok", "OK", None), ("cancel", "Cancel", None), ("remove", "Remove", None), ("delete", "Delete", None), ("save", "Save", None),
 ("search", "Search", None), ("export", "Export", None), ("back", "Back", None), ("continue_", "Continue", None), ("join", "Join", None),
 ("approve", "Approve", None), ("deny", "Deny", None),
 ("confirm_show", "Confirm it is you to show passwords", "Potwierdź, że to Ty, aby pokazać hasła"),
 ("confirm_fill", "Confirm it is you to fill a password", "Potwierdź, że to Ty, aby wypełnić hasło"),
 ("confirm_approve", "Confirm it is you to add a device", "Potwierdź, że to Ty, aby dodać urządzenie"),
 ("confirm_remove", "Confirm it is you to remove a device", "Potwierdź, że to Ty, aby usunąć urządzenie"),
 ("confirm_export", "Confirm it is you to export every password", "Potwierdź, że to Ty, aby wyeksportować wszystkie hasła"),
 ("set_no_lock", "This phone has no screen lock, so Hush cannot ask it is you before showing a password, exporting or adding a device. Set one in the phone's Settings, under Security.", "Ten telefon nie ma blokady ekranu, więc Hush nie może sprawdzić, że to Ty, zanim pokaże hasło, wyeksportuje je lub doda urządzenie. Ustaw ją w Ustawieniach telefonu, w sekcji Zabezpieczenia."),
 ("something_wrong", "Something went wrong", "Coś poszło nie tak"),
 ("engine_not_running", "The engine is not running", None),
 # devices
 ("dev_waiting", "Waiting for your approval", None),
 ("dev_approve_only", "Approve only if this exact code is shown on that device.", None),
 ("dev_yours", "Your devices", None), ("dev_this", "This device", None), ("dev_connected", "Connected", None), ("dev_offline", "Offline", None),
 ("dev_net_note", "Other devices on this network find this one automatically. Over a VPN, give them this port and your VPN address.",
  "Inne urządzenia w tej sieci znajdą to urządzenie same. Przez VPN podaj im ten port i swój adres VPN."),
 ("dev_remove_title", "Remove %1$s?", "Usunąć %1$s?"),
 ("dev_remove_body", "New passwords will use a key it never gets, and it erases its passwords and clips when it next comes online. If it was lost or stolen, also change the passwords that mattered.", None),
 ("dev_removed", "%1$s removed", "Usunięto %1$s"),
 # clips
 ("clips_empty", "No clips yet. Copy something on another device, or send what is on this one with the button above. Clips are kept for 24 hours.",
  "Schowek jest pusty. Skopiuj coś na innym urządzeniu albo wyślij zawartość tego przyciskiem powyżej. Elementy są przechowywane przez 24 godziny."),
 ("clip_unknown", "unknown", "nieznane"), ("clip_on_demand", "on demand", None), ("clip_offline", "offline", None),
 ("clip_pin", "Pin", None), ("clip_unpin", "Unpin", None),
 ("clip_send", "Send clipboard", "Wyślij schowek"), ("clip_share", "Share", "Udostępnij"),
 ("clip_copied", "Copied", None), ("clip_fetched", "Fetched", "Pobrano"),
 ("clip_sent", "Sent to your other devices", None), ("clip_empty_board", "The clipboard is empty", "Schowek jest pusty"),
 # age
 ("age_now", "now", "teraz"), ("age_s", "%1$d s", "%1$d s"), ("age_m", "%1$d m", "%1$d min"), ("age_h", "%1$d h", "%1$d godz."), ("age_d", "%1$d d", "%1$d d"),
 # passwords
 ("pw_title", "Passwords", None), ("pw_new", "New password", None), ("pw_one", "Password", None),
 ("pw_hide", "Hide", "Ukryj"), ("pw_reveal", "Reveal", "Pokaż"), ("pw_copy", "Copy password", None),
 ("kind_login", "Login", None), ("kind_apikey", "API key", None), ("kind_other", "Other", None),
 ("field_access_key", "Access key ID", None), ("field_secret_key", "Secret access key", None),
 ("field_label", "Label", None), ("field_value", "Value", None), ("field_add", "Add field", None), ("field_remove", "Remove field", None),
 ("field_secret", "Secret", None), ("field_show", "Show value", None), ("field_hide", "Hide value", None),
 ("field_copy", "Copy %1$s", "Kopiuj: %1$s"),
 ("field_need_label", "Every field needs a label.", None), ("field_dup", "Two fields have the same label.", None),
 ("field_note", "A locked field is masked and asks for your screen lock before it is shown or copied, like a password.",
  "Zablokowane pole jest maskowane i przed pokazaniem lub skopiowaniem prosi o odblokowanie ekranu, tak jak hasło."),
 ("pw_notes", "Notes", None), ("pw_name", "Title", None), ("pw_site", "Website", None), ("pw_user", "Username", None), ("pw_add", "Add", None),
 ("pw_note_sensitive", "Copied passwords are marked sensitive, clear from the clipboard after 30 seconds and are never sent to your other devices.",
  "Skopiowane hasła są oznaczone jako poufne, znikają ze schowka po 30 sekundach i nigdy nie trafiają na Twoje pozostałe urządzenia."),
 ("pw_delete_title", "Delete this password?", "Usunąć to hasło?"),
 ("pw_delete_body", "It is removed from all your devices.", "Zniknie ze wszystkich Twoich urządzeń."),
 ("pw_copied", "Copied. Clears in 30 seconds.", None),
 # settings
 ("set_identity", "Identity", None), ("set_unnamed", "Unnamed identity", None), ("set_new_name", "New name", None), ("set_rename", "Rename", None),
 ("set_name_note", "Your other devices see this name when they join.", None), ("set_renamed", "Renamed", "Zmieniono nazwę"),
 ("set_network", "Network", None),
 ("set_this_device", "This device: %1$s", "To urządzenie: %1$s"), ("set_listening", "Listening on %1$s", "Nasłuchuje na %1$s"),
 ("set_pause", "Pause recording", "Wstrzymaj zapisywanie"),
 ("set_previews", "Show previews on my other devices", None),
 ("set_previews_note", "When on, your other devices see the first 80 characters of text you send from here at once. When off, they see only that it is text and its size until you paste it there.", None),
 ("set_keep_title", "Clip history", None),
 ("set_keep_for", "Keep clips for", None), ("set_keep_max", "Keep at most", None), ("set_keep_no_limit", "No limit", None),
 ("set_keep_10m", "10 minutes", None), ("set_keep_1h", "1 hour", None), ("set_keep_8h", "8 hours", None), ("set_keep_24h", "24 hours", None),
 ("set_keep_note", "Pinned clips are always kept. The time also sets how long what you send from here stays on your other devices.", None),
 ("clip_text_size", "Text, %1$s", "Tekst, %1$s"), ("clip_image_size", "Image, %1$s", "Obraz, %1$s"), ("clip_file_size", "File, %1$s", "Plik, %1$s"),
 ("set_pause_note", "Android lets apps read the clipboard only while they are on screen, so Hush sends only when you tap the send button in Clips.",
  "Android pozwala aplikacjom czytać schowek tylko wtedy, gdy są na ekranie, więc Hush wysyła tylko po dotknięciu przycisku wysyłania w zakładce Schowek."),
 ("set_export", "Export passwords (encrypted)…", None),
 ("set_backups", "Backups", "Kopie zapasowe"),
 ("set_last_backup", "Last backup: %1$s", "Ostatnia kopia: %1$s"),
 ("set_none_yet", "none yet", "jeszcze nie"),
 ("set_backup_save", "Save a backup…", "Zapisz kopię…"),
 ("set_backup_restore", "Restore from a backup…", "Przywróć z kopii…"),
 ("set_backup_restore_title", "Restore from a backup", "Przywracanie z kopii"),
 ("set_backup_restore_body", "Type your 24 recovery words: they open the backup. Passwords that are missing come back; those you still have, or deleted since, are left as they are.", "Wpisz 24 słowa odzyskiwania: otwierają one kopię. Brakujące hasła wrócą; te, które nadal masz albo usunięte od tego czasu, zostaną bez zmian."),
 ("set_backups_note", "Every day Hush keeps a backup on this phone that only your 24 recovery words open. Save one elsewhere as well, in case you lose this phone. An encrypted export opens with a passphrase instead.", "Codziennie Hush zapisuje na tym telefonie kopię, którą otwierają tylko Twoje 24 słowa odzyskiwania. Zapisz ją także gdzie indziej, na wypadek utraty telefonu. Zaszyfrowany eksport otwiera się zamiast tego hasłem."),
 ("words_label", "Your 24 recovery words", "Twoje 24 słowa odzyskiwania"),
 ("restore", "Restore", "Przywróć"),
 ("dev_conflict", "Two of your devices removed each other, so both are out of the network. Settle it with your recovery words: remove the one you no longer trust.", "Dwa Twoje urządzenia usunęły się nawzajem, więc oba są poza siecią. Rozstrzygnij to słowami odzyskiwania: usuń to, któremu już nie ufasz."),
 ("dev_conflict_remove", "Two of your devices removed each other. Type your 24 recovery words to settle it: this removal is then signed with them, and the device you keep is back in your network.", "Dwa Twoje urządzenia usunęły się nawzajem. Wpisz 24 słowa odzyskiwania, aby to rozstrzygnąć: to usunięcie zostanie nimi podpisane, a urządzenie, które zostawiasz, wróci do Twojej sieci."),
 ("set_backup_note", "A backup plus your 24-word recovery phrase restores everything if you lose every device.", None),
 ("set_autofill", "Autofill and keyboard", "Autouzupełnianie i klawiatura"),
 ("set_autofill_how", "Settings → Passwords & accounts → Autofill service → Hush.", "Ustawienia → Hasła i konta → Usługa autouzupełniania → Hush."),
 ("set_about", "About", None), ("set_privacy", "Nothing leaves your devices. No telemetry.", "Nic nie opuszcza Twoich urządzeń. Bez telemetrii."),
 ("pw_empty", "No passwords yet. Add one, or import an Apple Passwords export from Settings.",
  "Nie ma jeszcze haseł. Dodaj hasło albo zaimportuj eksport z Haseł Apple w Ustawieniach."),
 # saving typed passwords
 ("af_save", "Save to Hush", "Zapisz w Hush"), ("af_saved", "Saved to Hush", "Zapisano w Hush"),
 ("af_updated", "Password updated in Hush", "Zaktualizowano hasło w Hush"),
 ("af_save_failed", "Could not save to Hush", "Nie udało się zapisać w Hush"),
 ("set_license", "Free software under the GNU GPL, version 3 or later.", "Wolne oprogramowanie na licencji GNU GPL w wersji 3 lub nowszej."),
 # bluetooth
 ("ble_switch", "Sync over Bluetooth", "Synchronizacja przez Bluetooth"),
 ("ble_note", "Lets your Mac or PC reach this phone over Bluetooth when you share no network. Only while Hush is open.",
  "Pozwala Twojemu Makowi lub komputerowi połączyć się z tym telefonem przez Bluetooth, gdy nie macie wspólnej sieci. Tylko gdy Hush jest otwarty."),
 ("ble_unavailable", "Bluetooth is off, or Hush is not allowed to use it.", "Bluetooth jest wyłączony albo Hush nie ma do niego zgody."),
 # wifi
 ("wifi_title", "Wi-Fi network", "Sieć Wi-Fi"), ("wifi_new", "New Wi-Fi network", "Nowa sieć Wi-Fi"), ("wifi_add", "Add Wi-Fi network", "Dodaj sieć Wi-Fi"),
 ("wifi_name", "Network name", "Nazwa sieci"), ("wifi_security", "Security", "Zabezpieczenia"), ("wifi_wpa", "WPA", "WPA"), ("wifi_wep", "WEP", "WEP"),
 ("wifi_open", "Open (no password)", "Otwarta (bez hasła)"), ("wifi_hidden", "Hidden network", "Sieć ukryta"), ("wifi_show_qr", "Show QR code", "Pokaż kod QR"),
 ("wifi_qr_note", "Point a phone's camera at this code to join.", "Skieruj aparat telefonu na ten kod, aby się połączyć."), ("wifi_delete_title", "Delete this network?", "Usunąć tę sieć?"),
 ("wifi_paste", "Paste Wi-Fi code", "Wklej kod Wi-Fi"), ("wifi_from_image", "Read QR code from an image", "Odczytaj kod QR z obrazu"),
 ("wifi_not_code", "That is not a Wi-Fi code.", "To nie jest kod sieci Wi-Fi."), ("wifi_no_qr", "No QR code found in that image.", "Nie znaleziono kodu QR na obrazie."),
 ("wifi_added", "Added to this phone's Wi-Fi networks.", "Dodano do sieci Wi-Fi tego telefonu."), ("wifi_not_added", "Not added.", "Nie dodano."),
 ("wifi_fallback", "Password copied. Choose the network in Wi-Fi settings and paste it.", "Hasło skopiowane. Wybierz sieć w ustawieniach Wi-Fi i wklej je."),
 ("wifi_needs_name", "Enter the network name first.", "Najpierw wpisz nazwę sieci."),
 ("otp_has", "Has a one-time code", None), ("otp_title", "One-time code", None), ("otp_copy", "Copy code", None),
 ("otp_placeholder", "otpauth:// link or setup key", None), ("otp_remove", "Remove one-time code", None),
 ("otp_note", "From the site's two-factor setup page. Hush then shows the code next to this login.", None),
 ("set_pass_title", "Passphrase for the backup", None),
 ("set_pass_note", "You will need it to import the backup. It cannot be recovered.", None),
 # onboarding
 ("ob_phrase", "Recovery phrase", None),
 ("ob_phrase_note", "Write these 24 words down, in order, and keep them somewhere safe. They are the only way back if you lose every device. They are shown once.",
  "Zapisz te 24 słowa po kolei i trzymaj je w bezpiecznym miejscu. To jedyna droga powrotu, jeśli stracisz wszystkie urządzenia. Są pokazywane tylko raz."),
 ("ob_no_file", "Write them on paper. Hush does not save them to a file: a file can be copied or synced without you noticing.", "Zapisz je na papierze. Hush nie zapisuje ich do pliku: plik można skopiować lub zsynchronizować bez Twojej wiedzy."),
 ("ob_wrote", "I wrote it down", "Słowa są zapisane"),
 ("ob_waiting", "Waiting for approval", "Czekam na zatwierdzenie"),
 ("ob_join_ask", "Does your other device show this code?", None),
 ("ob_join_same", "Yes, the same code", None),
 ("ob_join_different", "No, a different code", None),
 ("ob_join_confirmed", "Confirmed. Waiting for approval on the other device.", None),
 ("ob_join_granted", "The other device approved. Confirm the code here to finish.", None),
 ("ob_join_cancelled", "Join cancelled. If a code appeared that you did not expect, another device may be posing as yours.", None),
 ("ob_waiting_note", "On one of your other devices, open Hush and approve this device. Check that it shows exactly this code.",
  "Na jednym z pozostałych urządzeń otwórz Hush i zatwierdź to urządzenie. Sprawdź, czy pokazuje dokładnie ten kod."),
 ("ob_tagline", "Copy here. Paste there. Tell no one.", None),
 ("ob_intro", "Your clipboard and passwords, shared between your own devices. No server, no account.", None),
 ("ob_first", "This is my first device", None),
 ("ob_create_note", "Create a new identity. You will get a 24-word recovery phrase.", None),
 ("ob_identity_name", "Identity name", None), ("ob_create", "Create identity", None),
 ("ob_join_title", "Join my other devices", None), ("ob_looking", "Looking on your network…", None),
 ("ob_via", "via %1$s", "przez %1$s"), ("ob_or_address", "Or enter an address", None),
 ("ob_lost", "I lost all my devices", None),
 ("ob_enter_phrase", "Enter your 24-word recovery phrase", None),
 ("ob_name_optional", "Identity name (optional)", "Nazwa tożsamości (opcjonalna)"),
 ("ob_restore", "Restore identity", None),
 ("ob_restore_note", "Then import an encrypted backup from Settings to bring your passwords back.", None),
 # autofill / keyboard
 ("af_choose", "Hush: choose a password", "Hush: wybierz hasło"),
 ("af_this_app", "this app", "ta aplikacja"), ("af_unlocking", "Unlocking…", None), ("af_none", "No saved passwords.", "Brak zapisanych haseł."),
 ("af_matches", "Matches this site", "Pasuje do tej strony"),
 ("af_none_for_site", "No login is saved for %1$s.", "Dla %1$s nie zapisano żadnego hasła."),
 ("af_check_address", "Check the address before filling anything here. A site that only looks like yours is how passwords get stolen.", "Zanim cokolwiek tu wpiszesz, sprawdź adres. Strona, która tylko wygląda jak twoja, to sposób na kradzież haseł."),
 ("af_show_all", "Show all logins", "Pokaż wszystkie hasła"),
 ("af_not_saved_here", "None of these is saved for %1$s.", "Żadne z nich nie jest zapisane dla %1$s."),
 ("af_not_set_up", "Hush is not set up yet. Open Hush first.", "Hush nie jest jeszcze skonfigurowany. Najpierw otwórz Hush."),
 ("af_read_failed", "Could not read that password.", "Nie udało się odczytać tego hasła."),
 ("ime_switch", "Switch keyboard", "Zmień klawiaturę"), ("ime_password", "Password fields: use Autofill.", "Pola haseł: użyj autouzupełniania."),
 ("ime_none", "No clips on this device yet.", "Na tym urządzeniu nie ma jeszcze elementów."),
 ("ime_tap", "Tap a clip to type it.", "Dotknij elementu, aby go wpisać."),
 ("ime_setup", "Open Hush first to set it up.", "Najpierw otwórz Hush, aby go skonfigurować."),
 ("ime_secret", "Secret", None),
 ("ime_locked", "Unlock the phone to see your clips.", "Odblokuj telefon, aby zobaczyć swoje elementy."),
]
P = [  # plurals: key, English one/other, Polish one/few/many/other (CLDR)
 ("otp_left",
  {"one": "%1$d second left", "other": "%1$d seconds left"},
  {"one": "Została %1$d sekunda", "few": "Zostały %1$d sekundy", "many": "Zostało %1$d sekund", "other": "Zostało %1$d sekundy"}),
 ("set_restored",
  {"one": "Restored %1$d password.", "other": "Restored %1$d passwords."},
  {"one": "Przywrócono %1$d hasło.", "few": "Przywrócono %1$d hasła.", "many": "Przywrócono %1$d haseł.", "other": "Przywrócono %1$d hasła."}),
 ("set_imported",
  {"one": "Imported %1$d password. Delete the CSV file now: it holds it in plain text.", "other": "Imported %1$d passwords. Delete the CSV file now: it holds them in plain text."},
  {"one": "Zaimportowano %1$d hasło. Usuń teraz plik CSV: zawiera je jawnym tekstem.", "few": "Zaimportowano %1$d hasła. Usuń teraz plik CSV: zawiera je jawnym tekstem.",
   "many": "Zaimportowano %1$d haseł. Usuń teraz plik CSV: zawiera je jawnym tekstem.", "other": "Zaimportowano %1$d hasła. Usuń teraz plik CSV: zawiera je jawnym tekstem."}),
]

def q(s):
    s = escape(s).replace("'", "\\'").replace('"', '\\"')
    return ("\\" + s) if s.startswith(("@", "?")) else s

def write(lang, d):
    os.makedirs(d, exist_ok=True)
    out = ['<?xml version="1.0" encoding="utf-8"?>', '<!-- Generated by apps/android/l10n/gen.py. Do not edit by hand. -->', '<resources>']
    if lang == "en":
        out.append('    <string name="app_name" translatable="false">Hush</string>')
        out.append('    <string name="ime_label" translatable="false">Hush Clips</string>')
    for key, en, p in S:
        text = en if lang == "en" else (p or pl.get(en))
        if text is None:
            sys.exit(f"missing Polish for {key!r}: {en!r}")
        if lang != "en":
            if sorted(x[:3] for x in text.split("%")[1:]) != sorted(x[:3] for x in en.split("%")[1:]):
                sys.exit(f"format specifiers differ for {key}")
        out.append(f'    <string name="{key}">{q(text)}</string>')
    for key, e, p in P:
        out.append(f'    <plurals name="{key}">')
        for cat, t in (e if lang == "en" else p).items():
            out.append(f'        <item quantity="{cat}">{q(t)}</item>')
        out.append('    </plurals>')
    out.append('</resources>')
    open(os.path.join(d, "strings.xml"), "w", encoding="utf-8").write("\n".join(out) + "\n")

write("en", os.path.join(res, "values"))
write("pl", os.path.join(res, "values-pl"))
print("ok", len(S), "strings")

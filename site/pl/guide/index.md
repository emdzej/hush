# Jak to działa

Hush ma dwie równorzędne połowy na jednym silniku: **menedżer schowka** i **menedżer haseł** (dane logowania, kody jednorazowe i sieci Wi-Fi). Oba są replikowane między urządzeniami należącymi do Twojej **tożsamości**.

- Urządzenia znajdują się w sieci lokalnej (mDNS), w tailnecie, takim jak Tailscale, albo pod ręcznie podanym adresem.
- Bez żadnej wspólnej sieci telefon i komputer mogą się zsynchronizować przez **Bluetooth LE** (zobacz [Bez sieci](#bez-sieci)).
- Każde połączenie jest wzajemnie uwierzytelnione i szyfrowane end-to-end.
- Nic nie opuszcza Twoich urządzeń i nie ma telemetrii.

**Platformy:** macOS, Windows, Linux, iOS/iPadOS i Android.

## Bez sieci

Czasem Twoje urządzenia nie mają wspólnej sieci: w pociągu albo wtedy, gdy chcesz dać telefonowi hasło do Wi-Fi, zanim do tego Wi-Fi dołączy. Wtedy telefon i komputer rozmawiają przez Bluetooth LE. Połączenie nad nim jest takie samo jak przez Wi-Fi: te same klucze urządzeń, to samo szyfrowanie, ta sama synchronizacja. Bluetooth tylko przenosi bajty.

- Telefon (iPhone albo Android z włączonym Bluetooth w Ustawieniach) czeka na połączenie; komputer (macOS, Windows, Linux) go szuka.
- Łączą się tylko Twoje urządzenia: telefon podaje krótki token, który zmienia się co 15 minut i który rozpoznają tylko urządzenia Twojej tożsamości.
- Gdy pojawi się zwykła sieć, Hush przenosi na nią połączenie.
- Na iPhonie działa to, gdy Hush jest otwarty.

Dwa telefony albo dwa komputery nie połączą się jeszcze w ten sposób. Synchronizację przez Bluetooth sprawdzono od początku do końca na symulowanym łączu, jeszcze nie między prawdziwymi radiami.

::: tip Wczesna faza
Wszystkie pięć aplikacji działa i synchronizuje się ze sobą, ale Hush jest młody. Strona każdej platformy w [Aplikacjach](/pl/guide/apps) mówi, co sprawdzono, a czego nie. Zacznij od [Pierwszych kroków](/pl/guide/getting-started).
:::

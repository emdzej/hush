# Jak to działa

Hush ma dwie równorzędne połowy na jednym silniku: **menedżer schowka** i **menedżer haseł**. Oba są replikowane między urządzeniami należącymi do Twojej **tożsamości**.

- Urządzenia znajdują się w sieci lokalnej (mDNS), w tailnecie albo pod ręcznie podanym adresem.
- Każde połączenie jest wzajemnie uwierzytelnione i szyfrowane end-to-end.
- Nic nie opuszcza Twoich urządzeń i nie ma telemetrii.

**Platformy:** macOS, Windows, Linux, iOS/iPadOS i Android.

::: warning Wczesna faza prac
Hush powstaje publicznie. Istnieje już rdzeń (tożsamość, kryptografia, podpisany dziennik synchronizacji, szyfrowane przechowywanie); transport, wykrywanie urządzeń i aplikacje są następne.
:::

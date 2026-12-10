# Hasła

Długoterminowy sejf, zaszyfrowany i replikowany na każde urządzenie Twojej tożsamości. Mieści **dane logowania** (nazwa, adres, użytkownik, hasło, notatki i opcjonalnie konfiguracja kodów jednorazowych), **klucze i inne poświadczenia** złożone z pól nazwanych samodzielnie oraz **sieci Wi-Fi**.

- Na komputerze skrót otwiera **wybór danych logowania**, filtrowany po aplikacji lub witrynie, w której jesteś. Hasła są wpisywane w pole, więc nigdy nie przechodzą przez schowek.
- Na iPhonie i Androidzie Hush wypełnia dane logowania przez systemowe autouzupełnianie.
- Dane logowania należą do witryny, gdy obie są w tej samej domenie rejestrowalnej (według Public Suffix List, więc `accounts.example.com` pasuje do `example.com`, ale `a.github.io` nie pasuje do `b.github.io`). Gdy nic nie pasuje, autouzupełnianie nic nie podpowiada i proponuje **Pokaż wszystkie hasła**, więc podobnie wyglądająca witryna nie dostaje podpowiedzi. Na Androidzie adres witryny liczy się tylko od znanej przeglądarki; inne aplikacje pasują do loginów zapisanych dla tej aplikacji.
- Hasła skopiowane celowo nie trafiają do historii schowka i znikają po 30 sekundach.

## Zapisywanie podczas pisania

Gdy logujesz się albo zakładasz konto z hasłem, którego Hush nie zna, Hush proponuje je zapisać, tak jak zrobiłby to systemowy menedżer haseł:

- **Nowe dane logowania:** zostają zapisane, razem z witryną lub aplikacją, z której pochodzą.
- **Zmienione hasło** do danych, które Hush już ma: hasło jest aktualizowane na miejscu; nazwa, notatki i kod jednorazowy zostają.
- **To samo hasło:** nic się nie dzieje.

| Platforma | Jak |
|---|---|
| **iPhone / iPad** (iOS 26.2+) | Hush jest dostawcą autouzupełniania (Ustawienia → Ogólne → Autouzupełnianie i hasła). System pyta, czy zapisać w Hush, a Hush może też zaproponować silne hasło w formularzu rejestracji. |
| **Android** | Hush jest usługą autouzupełniania (w ustawieniach Androida, w sekcji haseł i autouzupełniania). Po wysłaniu formularza logowania Android pyta, czy zapisać nazwę użytkownika i hasło w Hush. |
| **macOS, Windows, Linux** | Jeszcze nie. Systemy komputerowe nie pozwalają menedżerowi haseł zobaczyć, co wpisujesz w przeglądarce; do tego potrzebne jest rozszerzenie przeglądarki, którego jeszcze nie ma. Dodaj dane logowania w Hush. |

## Klucze i inne poświadczenia

Nie wszystko jest nazwą użytkownika i hasłem. Klucz dostępu S3 to identyfikator klucza dostępu i tajny klucz dostępu; serwer może mieć hasło roota i kod odzyskiwania. Każdy wpis może mieć dodatkowe **pola**, każde z własną etykietą, wartością i oznaczeniem, czy jest **tajne**.

- **Dodaj** pozwala wybrać rodzaj: **Login**, **Klucz API** (z gotowymi polami *Identyfikator klucza dostępu* i *Tajny klucz dostępu*) albo **Inne** (same pola). Klucz ani inne poświadczenie nie potrzebuje nazwy użytkownika ani hasła.
- Tajne pole jest maskowane, a pokazuje się je i kopiuje tak jak hasło: kopia znika ze schowka po 30 sekundach, a na telefonie najpierw trzeba potwierdzić Face ID albo blokadą ekranu. Pozostałe pola są widoczne bez maskowania.
- W wyborze na komputerze **→** na wpisie z polami pokazuje, co można wpisać (nazwę użytkownika, hasło i każde pole, według etykiety); **Enter** wpisuje wybrane, a **Ctrl+C** (**⌘C** na Macu) je kopiuje. Wpis bez hasła otwiera tę listę po naciśnięciu Enter. Wartości są pobierane dopiero przy wyborze.
- Z wiersza poleceń: `hush vault add "AWS (Alex)" --field "Access key ID=AKIA…" --secret-field "Secret access key"` (o tajne wartości Hush pyta, nigdy nie bierze ich z wiersza poleceń), `hush vault get "AWS (Alex)" --field "Secret access key"` oraz `hush vault field ZAPYTANIE ETYKIETA [--secret] [--rm]`, aby ustawić albo usunąć pole.

Pola synchronizują się z wpisem i są szyfrowane jak hasło. Aplikacja sprzed wprowadzenia pól zachowuje je przy edycji wpisu.

## Kody jednorazowe

Dane logowania mogą przechowywać konfigurację uwierzytelniania dwuskładnikowego, więc Hush pokazuje 6-cyfrowy kod obok hasła, z odliczaniem. Wklej link `otpauth://` albo klucz konfiguracji podczas edycji albo odczytaj kod QR (zrzut ekranu w schowku na Macu, aparat na iPhonie). Kody z Haseł Apple przychodzą przy imporcie. Konfiguracja synchronizuje się z danymi logowania i jest szyfrowana jak hasło; same kody są wyliczane na każdym urządzeniu.

## Sieci Wi-Fi

Trzymaj sieci Wi-Fi obok danych logowania: nazwę, hasło, zabezpieczenia (WPA/WPA2/WPA3, WEP albo otwarta) i to, czy sieć jest ukryta.

- **Udostępnij ją kodem QR.** **Pokaż kod QR** wyświetla kod na Twoją prośbę; wyceluj w niego aparat telefonu, by dołączyć. Dopóki jest widoczny, okno jest wyłączone ze zrzutów ekranu. To standardowy kod `WIFI:`, który czytają aparaty iPhone'a i Androida.
- **Połącz się.** Aplikacje na Windows i Linuksa łączą się od razu; iPhone i Android najpierw pytają system. Aplikacja na Maca działa w piaskownicy App Sandbox i nie łączy się z sieciami; robi to `hush wifi join`.
- **Dodaj je.** Odczytaj kod QR z routera (aparatem na iPhonie, ze zrzutu ekranu w schowku na Macu) albo zaimportuj sieci, które komputer już zna: **Importuj zapisane sieci Wi-Fi** na Windowsie, **Importuj zapisane sieci** na Linuksie, a na Macu eksportem z aplikacji Hasła (albo poleceniem `hush wifi import`; system pyta wtedy o Twoje hasło przy każdej sieci, którą oddaje).

Sieci Wi-Fi nigdy nie są proponowane do wypełniania formularzy logowania.

::: details Z wiersza poleceń
```sh
hush wifi add "Dom" --security wpa      # hasło jest pobierane z monitu
hush wifi list
hush wifi qr "Dom"                      # rysuje kod w terminalu
hush wifi join "Dom"
hush wifi import                        # sieci, które zna ten komputer (na macOS: hush wifi import "Dom")
```
:::

## Import i eksport

Importuj z Haseł Apple: na iOS 26+ i macOS przez **Eksportuj dane do innej aplikacji** (bez pliku na dysku) albo z eksportu CSV, który potem warto usunąć. **Eksportuj zaszyfrowaną kopię…** zapisuje plik zaszyfrowany hasłem; razem z 24 słowami odzyskiwania pozwala wrócić, jeśli stracisz wszystkie urządzenia.

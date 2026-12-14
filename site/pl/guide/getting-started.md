# Pierwsze kroki

Hush to aplikacja na każdym z Twoich urządzeń. Aplikacja pilnuje małej usługi w tle (`hushd`), która zajmuje się synchronizacją; nie musisz jej uruchamiać sam. Wszystko da się też zrobić z wiersza poleceń (`hush`), pokazanego pod każdym krokiem.

Gotowych paczek do pobrania jeszcze nie ma: zbuduj aplikację dla swojej platformy ze źródeł. Paczki wydań będą miały skrypt instalacyjny, który ustawi wszystko dla Twojego użytkownika, bez uprawnień administratora: `install.sh` na macOS i Linuksie, `install.ps1` na Windowsie. Każdy ma też `--uninstall` (`-Uninstall` na Windowsie), który zostawia Twoje dane. Aplikacje mówią po polsku, jeśli system jest ustawiony na polski; nazwy przycisków w tym przewodniku pochodzą z nich.

## 1. Instalacja

| Platforma | Jak | Uwagi |
|---|---|---|
| **macOS** 14+, Apple silicon | Mac App Store, już wkrótce (ten sam zakup co na iPhone'a i iPada); do tego czasu ze źródeł: `apps/macos/build-app.sh` | Aplikacja w pasku menu ze skrótami globalnymi. Prosi o uprawnienie Dostępność, by wpisywać hasła. |
| **Windows** 10/11 | `cargo build --release -p hush-win -p hush-daemon -p hush-cli` | Aplikacja w zasobniku; zobacz [Aplikacje](/pl/guide/apps). |
| **Linux** (GTK 4) | `cd apps/linux && cargo build --release` | X11 w pełni, Wayland z ograniczeniami; zobacz [Aplikacje](/pl/guide/apps). |
| **iPhone / iPad** | [App Store](https://apps.apple.com/app/id6845405760) (jeden zakup, także Mac, gdy wersja się pojawi); albo ze źródeł `apps/ios`: `./build-rust.sh`, `xcodegen generate`, budowanie w Xcode | Klawiatura, AutoFill i udostępnianie do Hush. |
| **Android** 8+ | Google Play, już wkrótce; do tego czasu `apps/android`: `./build-rust.sh`, potem `./gradlew assembleDebug` | Usługa autouzupełniania i klawiatura ze schowkiem. |
| **Wiersz poleceń** | `cargo build --release` | `hushd` i `hush` w `target/release/`, na każdej z powyższych. |

Po instalacji uruchom Hush. Na komputerze siedzi w pasku menu lub zasobniku; za pierwszym razem okno otworzy się samo.

Co ustawiają skrypty instalacyjne (to warto wiedzieć, jeśli budujesz ze źródeł i sprzątasz ręcznie):

- **Linux:** programy w `~/.local/bin`, usługa użytkownika systemd (`hush.service`), która uruchamia `hushd` w sesji pulpitu, wpis w menu i wpis autostartu.
- **macOS:** aplikacja (z Mac App Store, gdy się tam pojawi, albo zbudowana samodzielnie) uruchamia własny `hushd`; skrypt nie jest potrzebny. `install.sh` z paczki `hush-cli-macos` służy do samego wiersza poleceń: `hushd` i `hush` w `~/.local/share/hush-cli`, dowiązane w `/usr/local/bin`, oraz agent logowania, który pilnuje `hushd`.
- **Windows:** programy w `%LOCALAPPDATA%\Programs\Hush`, dodane do PATH, skrót w menu Start i uruchamianie przy logowaniu (ten sam przełącznik co w Ustawieniach aplikacji).

## 2. Pierwsze urządzenie

Hush zaczyna od ekranu powitalnego. Nadaj tożsamości nazwę (zwykle własne imię: inne urządzenia zobaczą ją przy dołączaniu) i wybierz **Utwórz tożsamość**.

<div class="shots">
<figure><img src="/screens/mac-welcome.png" alt="Ekran powitalny Hush w macOS: nazwa tożsamości albo dołączenie do innego urządzenia" /><figcaption>Ekran powitalny na Macu.</figcaption></figure>
<figure><img src="/screens/mac-phrase.png" alt="24 słowa odzyskiwania z przyciskiem Save to file" /><figcaption>24 słowa odzyskiwania, pokazywane tylko raz.</figcaption></figure>
</div>

Hush pokaże wtedy **24 słowa odzyskiwania, tylko raz**. Zapisz je na papierze; Hush nie proponuje zapisu do pliku, bo plik można skopiować lub zsynchronizować bez Twojej wiedzy. To jedyna droga powrotu, jeśli stracisz wszystkie urządzenia; nikt ich za Ciebie nie odzyska. Zaznacz pole, by przejść dalej.

::: details Z wiersza poleceń
```sh
hushd &
hush init --name "Twoje imię"         # zapisz 24 słowa na papierze
```
:::

## 3. Kolejne urządzenie

Na nowym urządzeniu wybierz **Dołącz do moich urządzeń**. Pobliskie tożsamości są wymienione z nazwy, z urządzeniem, na którym je znaleziono („Alex, przez MacBook Pro”). Wybierz swoją, a nowe urządzenie pokaże **6-cyfrowy kod**.

Na urządzeniu, które już masz, prośba pojawi się w **Urządzenia** z tym samym kodem (i jako powiadomienie). Wybierz **Zatwierdź** tylko wtedy, gdy kody są identyczne; inny kod oznacza, że coś stoi pomiędzy, więc wybierz **Odrzuć**. Potem na nowym urządzeniu odpowiedz **Tak, ten sam kod**: dołączy dopiero, gdy obie strony to sprawdzą. Urządzenie podszywające się pod Twoje pokazałoby inny kod albo na Twoim urządzeniu nie pojawiłaby się żadna prośba.

<div class="shots">
<figure><img src="/screens/mac-window-devices.png" alt="Strona Devices w macOS z prośbą o dołączenie, kodem i adresami tego Maca" /><figcaption>Zatwierdzanie nowego urządzenia na Macu.</figcaption></figure>
<figure><img src="/screens/linux-devices.png" alt="Strona Devices w Linuksie z oczekującą prośbą" /><figcaption>To samo w Linuksie.</figcaption></figure>
</div>

W jednej sieci urządzenia znajdują się same. Przez VPN, np. Tailscale, wpisz adres drugiego urządzenia: strona **Urządzenia** pokazuje adresy tego urządzenia (sieć lokalna i Tailscale) do skopiowania.

::: details Z wiersza poleceń
Na nowym urządzeniu:
```sh
hush discover                 # tożsamości i urządzenia w sieci
hush join "MacBook Pro"       # albo adres: hush join 100.64.0.7:4433
                              # potem pyta: czy drugie urządzenie pokazuje ten sam kod?
```
Na urządzeniu, któremu już ufasz:
```sh
hush pending                  # ten sam kod i nazwa urządzenia
hush approve "123 456"
```
:::

## 4. Kopiuj tu, wklejaj tam

Kopiuj jak zwykle. Pozostałe urządzenia od razu pokażą element na liście, ale treść zostaje na miejscu, dopóki jej tam nie wkleisz.

| Skrót (macOS) | Windows / Linux | Działanie |
|---|---|---|
| ⌥⌘V | Ctrl+Alt+V | Wkleja najnowszy element skopiowany na innym urządzeniu |
| ⌥⇧⌘V | Ctrl+Alt+Shift+V | Otwiera wybór ze schowka przy kursorze |
| ⌥⌘P | Ctrl+Alt+P | Otwiera wybór danych logowania przy kursorze |

Strona **Schowek** w oknie pokazuje wszystko z ostatnich 24 godzin, pozwala przypiąć element i wysłać tekst lub plik. Na iPhonie udostępnij cokolwiek do **Hush** z arkusza udostępniania albo wklej klawiaturą Hush. Przed pracą z wrażliwymi danymi włącz **Wstrzymaj zapisywanie tego, co kopiuję** w Ustawieniach; to, co menedżer haseł oznaczy jako poufne, nigdy nie jest zapisywane.

<div class="shots">
<figure><img src="/screens/mac-window-clips.png" alt="Strona Clips w macOS" /><figcaption>Elementy ze wszystkich urządzeń, od najnowszych.</figcaption></figure>
<figure><img src="/screens/pl/ios-clips.png" alt="Schowek na iPhonie" /><figcaption>Te same elementy na iPhonie.</figcaption></figure>
</div>

::: details Z wiersza poleceń
```sh
hush send "https://example.com"     # albo potokiem: echo hej | hush send
hush clips                          # ostatnie elementy ze wszystkich urządzeń
hush paste --remote --copy          # najnowszy z innego urządzenia, do schowka
hush secret                         # wpisz go po znaku zachęty (albo przekaż potokiem): bez podglądu, znika po 60 sekundach
hush send --file raport.pdf         # obrazy i inne pliki też (do 100 MB)
hush pause                          # przestań zapisywać lokalne kopie
```
:::

## 5. Hasła

Zaimportuj hasła raz, na dowolnym urządzeniu; do pozostałych trafią same.

- **Z Haseł Apple** (macOS / iOS 26+): w aplikacji Hasła wybierz **Eksportuj dane do innej aplikacji** i wskaż Hush. Dane logowania trafiają wprost, bez pliku na dysku. (Na Macu wymaga to nowej aplikacji budowanej w Xcode; zobacz [Aplikacje](/pl/guide/apps).)
- **Z eksportu CSV** (Hasła Apple lub zgodne): **Importuj z Haseł Apple (CSV)…** w menu strony Passwords, a potem usuń plik.

Na iPhonie (iOS 26.2+) i Androidzie Hush proponuje też zapisanie danych logowania, gdy logujesz się gdzieś po raz pierwszy albo zmieniasz hasło; zobacz [Zapisywanie podczas pisania](/pl/guide/passwords#zapisywanie-podczas-pisania).

Wypełniaj je wyborem danych logowania (⌥⌘P), który wpisuje hasło w pole zamiast kłaść je do schowka, albo przez AutoFill na iPhonie (Ustawienia → Autouzupełnianie i hasła → Hush). Strona **Hasła** dodaje, edytuje i generuje hasła oraz robi zaszyfrowaną kopię (**Eksportuj zaszyfrowaną kopię…**).

**Kody jednorazowe.** Hasło może przechowywać konfigurację uwierzytelniania dwuskładnikowego, więc Hush pokazuje 6-cyfrowy kod obok hasła, z odliczaniem. Gdy strona proponuje aplikację uwierzytelniającą, edytuj hasło i wklej link `otpauth://` albo klucz konfiguracji w polu **Kod jednorazowy**. Na Macu **Odczytaj kod QR** odczyta kod ze zrzutu ekranu w schowku (⌃⇧⌘4), na iPhonie **Zeskanuj kod QR** użyje aparatu. Kody zaimportowane z Haseł Apple przychodzą same. Konfiguracja synchronizuje się z hasłem i jest szyfrowana tak samo; kody są wyliczane na każdym urządzeniu i nigdy nie trafiają do historii schowka. ⌥⌘P, a potem ⌘O wpisuje kod, a AutoFill proponuje go w polach na kod (macOS 15, iOS 18).

<div class="shots">
<figure><img src="/screens/mac-window-passwords.png" alt="Strona Passwords w macOS" /><figcaption>Hasła na Macu.</figcaption></figure>
<figure><img src="/screens/pl/ios-passwords.png" alt="Hasła na iPhonie" /><figcaption>I na iPhonie.</figcaption></figure>
</div>

::: details Z wiersza poleceń
```sh
hush vault import hasla.csv         # potem usuń plik
hush vault list
hush vault get github -p            # tylko hasło
hush vault add "Example" --url https://example.com --user ja
hush vault otp example              # wklej konfigurację kodu jednorazowego (pyta o nią)
hush vault code example             # bieżący kod i ile sekund zostało
hush vault export kopia.hush        # zaszyfrowane frazą
```
:::

**Sieci Wi-Fi** są w tym samym sejfie: dodaj sieć przez **Dodaj sieć Wi-Fi**, pokaż jej kod QR, by telefon dołączył, albo połącz się z niej w aplikacji. Zobacz [Sieci Wi-Fi](/pl/guide/passwords#sieci-wi-fi).

## 6. Usuwanie urządzenia i odzyskiwanie

Zgubione urządzenie usuniesz na stronie **Urządzenia** (albo `hush remove tablet`). Żadne urządzenie mu już nie ufa, a nowe hasła używają świeżego klucza, którego ono nie dostanie. Jeśli znów połączy się z siecią, skasuje swoje hasła i schowek, ale urządzenie w cudzych rękach może tego nie zrobić, więc zmień ważne hasła.

Jeśli skonfigurujesz nowe urządzenie 24 słowami, gdy Twoje pozostałe urządzenia wciąż działają, wpuszczą je z powrotem i dadzą mu wszystko. Jeśli stracisz **wszystkie** urządzenia, potrzebujesz też kopii zapasowej. Hush zapisuje ją codziennie na Twoich komputerach (zobacz [Kopie zapasowe](/pl/guide/identity#kopie-zapasowe)), a otworzą ją tylko te 24 słowa.

::: details Z wiersza poleceń
```sh
hush restore                           # pyta o 24 słowa; ta sama tożsamość co wcześniej
hush restore-backup "Hush backup 2026-12-05 1430.hushbackup"   # gdy nie zostało żadne inne urządzenie
```
:::

Same słowa przywracają tożsamość, nie dane: żaden serwer nie trzyma kopii. Dłuższy opis znajdziesz w [Wycieczce po Hush](/pl/guide/tour), a możliwości każdej platformy w [Aplikacjach](/pl/guide/apps).

# Pierwsze kroki

Hush to aplikacja na każdym z Twoich urządzeń. Aplikacja pilnuje małej usługi w tle (`hushd`), która zajmuje się synchronizacją; nie musisz jej uruchamiać sam. Wszystko da się też zrobić z wiersza poleceń (`hush`), pokazanego pod każdym krokiem.

Gotowych paczek do pobrania jeszcze nie ma: zbuduj aplikację dla swojej platformy ze źródeł. Interfejs aplikacji jest na razie po angielsku, więc nazwy przycisków podajemy w oryginale.

## 1. Instalacja

| Platforma | Jak | Uwagi |
|---|---|---|
| **macOS** 14+ | `apps/macos/build-app.sh`, potem przenieś `build/Hush.app` do Aplikacji | Aplikacja w pasku menu ze skrótami globalnymi. Prosi o uprawnienie Dostępność, by wpisywać hasła. |
| **Windows** 10/11 | `cargo build --release -p hush-win -p hush-daemon -p hush-cli` | Aplikacja w zasobniku; zobacz [Aplikacje](/pl/guide/apps). |
| **Linux** (GTK 4) | `cd apps/linux && cargo build --release` | X11 w pełni, Wayland z ograniczeniami; zobacz [Aplikacje](/pl/guide/apps). |
| **iPhone / iPad** | `apps/ios`: `./build-rust.sh`, `xcodegen generate`, budowanie w Xcode | Klawiatura, AutoFill i udostępnianie do Hush. |
| **Wiersz poleceń** | `cargo build --release` | `hushd` i `hush` w `target/release/`, na każdej z powyższych. |

Po instalacji uruchom Hush. Na komputerze siedzi w pasku menu lub zasobniku; za pierwszym razem okno otworzy się samo.

## 2. Pierwsze urządzenie

Hush zaczyna od ekranu powitalnego. Nadaj tożsamości nazwę (zwykle własne imię: inne urządzenia zobaczą ją przy dołączaniu) i wybierz **Create identity**.

<div class="shots">
<figure><img src="/screens/mac-welcome.png" alt="Ekran powitalny Hush w macOS: nazwa tożsamości albo dołączenie do innego urządzenia" /><figcaption>Ekran powitalny na Macu.</figcaption></figure>
<figure><img src="/screens/mac-phrase.png" alt="24 słowa odzyskiwania z przyciskiem Save to file" /><figcaption>24 słowa odzyskiwania, pokazywane tylko raz.</figcaption></figure>
</div>

Hush pokaże wtedy **24 słowa odzyskiwania, tylko raz**. Zapisz je albo użyj **Save to file…** i trzymaj plik poza siecią. To jedyna droga powrotu, jeśli stracisz wszystkie urządzenia; nikt ich za Ciebie nie odzyska. Zaznacz pole, by przejść dalej.

::: details Z wiersza poleceń
```sh
hushd &
hush init --name "Twoje imię"         # --save slowa.txt zapisze też słowa do pliku
```
:::

## 3. Kolejne urządzenie

Na nowym urządzeniu wybierz **Join my other devices**. Pobliskie tożsamości są wymienione z nazwy, z urządzeniem, na którym je znaleziono („Alex, via MacBook Pro”). Wybierz swoją, a nowe urządzenie pokaże **6-cyfrowy kod**.

Na urządzeniu, które już masz, prośba pojawi się w **Devices** z tym samym kodem (i jako powiadomienie). Wybierz **Approve** tylko wtedy, gdy kody są identyczne; inny kod oznacza, że coś stoi pomiędzy, więc wybierz **Deny**.

<div class="shots">
<figure><img src="/screens/mac-window-devices.png" alt="Strona Devices w macOS z prośbą o dołączenie, kodem i adresami tego Maca" /><figcaption>Zatwierdzanie nowego urządzenia na Macu.</figcaption></figure>
<figure><img src="/screens/linux-devices.png" alt="Strona Devices w Linuksie z oczekującą prośbą" /><figcaption>To samo w Linuksie.</figcaption></figure>
</div>

W jednej sieci urządzenia znajdują się same. Przez VPN, np. Tailscale, wpisz adres drugiego urządzenia: strona **Devices** pokazuje adresy tego urządzenia (sieć lokalna i Tailscale) do skopiowania.

::: details Z wiersza poleceń
Na nowym urządzeniu:
```sh
hush discover                 # tożsamości i urządzenia w sieci
hush join "MacBook Pro"       # albo adres: hush join 100.64.0.7:4433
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

Strona **Clips** w oknie pokazuje wszystko z ostatnich 24 godzin, pozwala przypiąć element i wysłać tekst lub plik. Na iPhonie udostępnij cokolwiek do **Hush** z arkusza udostępniania albo wklej klawiaturą Hush. Przed pracą z wrażliwymi danymi włącz **Pause recording what I copy** w Settings; to, co menedżer haseł oznaczy jako poufne, nigdy nie jest zapisywane.

<div class="shots">
<figure><img src="/screens/mac-window-clips.png" alt="Strona Clips w macOS" /><figcaption>Elementy ze wszystkich urządzeń, od najnowszych.</figcaption></figure>
<figure><img src="/screens/ios-clips.png" alt="Schowek na iPhonie" /><figcaption>Te same elementy na iPhonie.</figcaption></figure>
</div>

::: details Z wiersza poleceń
```sh
hush send "https://example.com"     # albo potokiem: echo hej | hush send
hush clips                          # ostatnie elementy ze wszystkich urządzeń
hush paste --remote --copy          # najnowszy z innego urządzenia, do schowka
hush secret "tok_abc123"            # bez podglądu, znika po 60 sekundach
hush send --file raport.pdf         # obrazy i inne pliki też (do 100 MB)
hush pause                          # przestań zapisywać lokalne kopie
```
:::

## 5. Hasła

Zaimportuj hasła raz, na dowolnym urządzeniu; do pozostałych trafią same.

- **Z Haseł Apple** (macOS / iOS 26+): w aplikacji Hasła wybierz **Eksportuj dane do innej aplikacji** i wskaż Hush. Dane logowania trafiają wprost, bez pliku na dysku. (Na Macu wymaga to nowej aplikacji budowanej w Xcode; zobacz [Aplikacje](/pl/guide/apps).)
- **Z eksportu CSV** (Hasła Apple lub zgodne): **Import from Apple Passwords (CSV)…** w menu strony Passwords, a potem usuń plik.

Wypełniaj je wyborem danych logowania (⌥⌘P), który wpisuje hasło w pole zamiast kłaść je do schowka, albo przez AutoFill na iPhonie (Ustawienia → Autouzupełnianie i hasła → Hush). Strona **Passwords** dodaje, edytuje i generuje hasła oraz robi zaszyfrowaną kopię (**Export an encrypted backup…**).

<div class="shots">
<figure><img src="/screens/mac-window-passwords.png" alt="Strona Passwords w macOS" /><figcaption>Hasła na Macu.</figcaption></figure>
<figure><img src="/screens/ios-passwords.png" alt="Hasła na iPhonie" /><figcaption>I na iPhonie.</figcaption></figure>
</div>

::: details Z wiersza poleceń
```sh
hush vault import hasla.csv         # potem usuń plik
hush vault list
hush vault get github -p            # tylko hasło
hush vault add "Example" --url https://example.com --user ja
hush vault export kopia.hush        # zaszyfrowane frazą
```
:::

## 6. Usuwanie urządzenia i odzyskiwanie

Zgubione urządzenie usuniesz na stronie **Devices** (albo `hush remove tablet`). Żadne urządzenie mu już nie ufa, a nowe hasła używają świeżego klucza, którego ono nie dostanie. Zachowuje to, co zdążyło zsynchronizować, więc zmień ważne hasła.

Jeśli stracisz **wszystkie** urządzenia, potrzebujesz dwóch rzeczy: 24 słów i zaszyfrowanej kopii. Na świeżej instalacji wybierz **I lost all my devices**, wpisz słowa, a potem zaimportuj kopię.

::: details Z wiersza poleceń
```sh
hush restore                           # pyta o 24 słowa; ta sama tożsamość co wcześniej
hush vault import-encrypted kopia.hush
```
:::

Same słowa przywracają tożsamość, nie dane: żaden serwer nie trzyma kopii. Dłuższy opis znajdziesz w [Wycieczce po Hush](/pl/guide/tour), a możliwości każdej platformy w [Aplikacjach](/pl/guide/apps).

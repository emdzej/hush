# Aplikacje

Hush to natywna aplikacja na każdą platformę. Każda ma okno do konfiguracji i zarządzania wszystkim (tożsamość, schowek, hasła, urządzenia, ustawienia), a na komputerach także globalne skróty i małe okna wyboru przy kursorze. Aplikacje są cienkie: synchronizacją i kryptografią zajmuje się usługa w tle (`hushd`), dostępna też z wiersza poleceń.

## macOS

Aplikacja w pasku menu (SwiftUI i AppKit) z oknem zarządzania, globalnymi skrótami i oknem wyboru, które otwiera się **przy kursorze tekstu** w aplikacji, w której piszesz.

<div class="shots">
<figure><img src="/screens/mac-window-passwords.png" alt="Okno Hush w macOS, strona Hasła" /><figcaption><b>Okno.</b> Schowek, Hasła, Urządzenia i Ustawienia; otwierasz je z paska menu.</figcaption></figure>
<figure><img src="/screens/mac-window-passwords-dark.png" alt="Ta sama strona w trybie ciemnym" /><figcaption>Dopasowuje się do wyglądu systemu.</figcaption></figure>
</div>

<div class="shots">
<figure>
<img src="/screens/mac-clips.png" alt="Okno wyboru schowka Hush z odnośnikiem, notatką, obrazem, plikiem PDF i elementem z urządzenia offline" />
<figcaption><b>Wybór ze schowka.</b> Ostatnie kopie ze wszystkich urządzeń. Ikona chmury oznacza, że treść zostanie pobrana przy wklejeniu; wyszarzony wiersz to urządzenie, które ją ma, ale jest offline.</figcaption>
</figure>
<figure>
<img src="/screens/mac-passwords.png" alt="Okno wyboru danych logowania Hush z sześcioma wpisami i ukrytymi hasłami" />
<figcaption><b>Wybór danych logowania.</b> Hasła pozostają ukryte. Wybrane dane są wpisywane w pole i nigdy nie przechodzą przez schowek.</figcaption>
</figure>
</div>

| Skrót | Działanie |
|---|---|
| ⌥⌘V | Wklej najnowszy element skopiowany na innym urządzeniu |
| ⌥⇧⌘V | Otwórz wybór ze schowka (ostatnie 24 godziny, wyszukiwanie, ⌘P przypina) |
| ⌥⌘P | Otwórz wybór danych logowania |

W oknie wyboru ↑ ↓ przesuwają, ↵ wybiera, esc zamyka, `1`–`9` wybierają wiersz, a pisanie wyszukuje. W wyborze danych logowania ↵ wpisuje hasło, ⇥ wpisuje nazwę użytkownika, Tab i hasło, ⌘U tylko nazwę użytkownika, ⌘O kod jednorazowy, ⌘R pokazuje zaznaczone hasło na 10 sekund, a ⌘C kopiuje je (schowek jest czyszczony po 30 sekundach).

### Zachowanie

- **Nigdy nie przejmuje fokusu.** Okno wyboru jest panelem bez aktywacji, więc aplikacja, w której pisałeś, pozostaje na wierzchu i zachowuje zaznaczenie.
- **Otwiera się tam, gdzie piszesz.** Pozycja kursora pochodzi z interfejsu Dostępności. Jeśli aplikacja jej nie udostępnia (niektóre terminale i aplikacje Electron), okno pojawia się przy aktywnym polu, a potem przy wskaźniku myszy.
- **Elementy się wkleja, hasła się wpisuje.** Element trafia do schowka, jest wklejany przez ⌘V, a poprzednia zawartość schowka wraca. Hasło jest wysyłane jako zdarzenia klawiszy i nigdy nie trafia do schowka.
- **Nie widać go na zrzutach ekranu.** Okno wyboru jest wyłączone z przechwytywania ekranu.

### Instalacja

**Już wkrótce w Mac App Store**: [zakup w App Store](https://apps.apple.com/app/id6845405760) na iPhone'a i iPada obejmie też Maca. Do tego czasu można zbudować go samodzielnie:

```sh
cd apps/macos && ./build-app.sh     # budowanie w Xcode: build/Hush.app z rozszerzeniami, hushd i hush
open build/Hush.app
```

Nadaj uprawnienie **Dostępność** w Ustawieniach systemowych > Prywatność i ochrona > Dostępność (w macOS 27: **Sterowanie urządzeniami i dostęp do danych**). Bez niego okno otwiera się przy wskaźniku myszy, elementy zostają w schowku do ręcznego wklejenia, a hasła nie mogą być wpisywane. Monitorowanie wejścia nie jest potrzebne. Budowanie wymaga Xcode zalogowanego do zespołu deweloperskiego (ustawionego w `apps/macos/project.yml`); `UNSIGNED=1 ./build-app.sh` tworzy aplikację podpisaną lokalnie (ad hoc), w której rozszerzenia nie działają.

**Podpisane i zainstalowane, jeszcze niewypróbowane:** **dostawca AutoFill**, dzięki któremu pola haseł w Safari i innych aplikacjach proponują dane z Hush (najpierw Touch ID lub hasło), **rozszerzenie udostępniania** (Udostępnij → Hush wysyła od razu) oraz Hush jako cel funkcji **Eksportuj dane do innej aplikacji** w Hasłach Apple. macOS rejestruje oba rozszerzenia; AutoFill włączysz w Ustawieniach systemowych > Ogólne > Autouzupełnianie i hasła.

**Wi-Fi i Bluetooth.** Sieci Wi-Fi mają własną stronę w oknie, z kodem QR (na prośbę). Aplikacja działa w piaskownicy App Sandbox, więc nie łączy się z sieciami i nie odczytuje tych, które zna Mac: dodasz je eksportem z aplikacji Hasła albo poleceniem `hush wifi import`. `hushd` aplikacji szuka Twojego telefonu przez Bluetooth, gdy nie mają wspólnej sieci; macOS za pierwszym razem pyta o dostęp do Bluetooth. Zapisywanie haseł wpisanych w Safari nie jest jeszcze możliwe na macOS: Apple daje to menedżerom haseł tylko na iOS.

## iOS i iPadOS

Aplikacja SwiftUI z wbudowanym silnikiem w Ruście, rozszerzenie klawiatury ze schowkiem, dostawca AutoFill dla haseł i rozszerzenie udostępniania. iOS nie ma globalnych skrótów i nie pozwala aplikacjom obserwować schowka w tle, więc na iOS wysyłasz przyciskiem albo arkuszem udostępniania, a wklejasz klawiaturą Hush.

<a class="hush-badge" href="https://apps.apple.com/app/id6845405760"><img class="only-light" src="/badges/app-store-black-pl.svg" alt="Pobierz w App Store" /><img class="only-dark" src="/badges/app-store-white-pl.svg" alt="Pobierz w App Store" /></a>

<div class="shots phones">
<figure><img src="/screens/pl/ios-first-run.png" alt="Ekran powitalny Hush: utwórz tożsamość lub dołącz do wykrytego urządzenia" /><figcaption>Pierwsze uruchomienie: utwórz tożsamość albo dołącz do urządzenia znalezionego w sieci.</figcaption></figure>
<figure><img src="/screens/pl/ios-join-code.png" alt="Sześciocyfrowy kod widoczny podczas oczekiwania na zatwierdzenie" /><figcaption>Ten sam kod pojawia się na urządzeniu, które Cię zatwierdza.</figcaption></figure>
<figure><img src="/screens/pl/ios-clips.png" alt="Lista elementów schowka z obrazem" /><figcaption>Elementy z Twoich pozostałych urządzeń; treść jest pobierana po otwarciu.</figcaption></figure>
<figure><img src="/screens/pl/ios-password-detail.png" alt="Wpis z ukrytym hasłem" /><figcaption>Hasła są ukryte; skopiowane znikają ze schowka po 30 sekundach.</figcaption></figure>
<figure><img src="/screens/pl/ios-devices.png" alt="Lista urządzeń z połączonym MacBookiem Pro" /><figcaption>Twoje urządzenia i stan połączenia.</figcaption></figure>
</div>

**Co sprawdzono:** aplikacja buduje się i działa w symulatorze iOS, znalazła Maca przez mDNS, dołączyła do niego z zgodnymi kodami po zatwierdzeniu, zsynchronizowała hasła i pobrała obraz na żądanie zaszyfrowanym połączeniem. Baza jest zaszyfrowana i leży we współdzielonym kontenerze App Group.

**Klawiatura Hush działa w innej aplikacji.** W symulatorze, po dodaniu klawiatury w Ustawieniach i wybraniu jej w Safari, elementy z Maca pojawiły się jako kafelki, a dotknięcie jednego wstawiło dokładnie ten tekst do pola na stronie. Działa bez „Zezwól na pełny dostęp”, zajmuje około 28 MB (limit na urządzeniach to około 48 MB) i nie otwiera połączeń sieciowych: tylko czyta współdzieloną bazę.

<div class="shots phones">
<figure><img src="/screens/ios-keyboard.png" alt="Klawiatura Hush w Safari z ostatnimi elementami jako kafelkami i wstawionym tekstem" /><figcaption>Klawiatura Hush w Safari: dotknij kafelka, aby wstawić tekst. (Pierwsza linia każdego kafelka jest lekko rozmyta, to znany błąd kosmetyczny.)</figcaption></figure>
</div>

**AutoFill wypełnia dane logowania w Safari** (symulator): Hush jest na liście w Autouzupełnianiu i hasłach, pojawia się przy polu hasła i po Face ID wpisuje nazwę użytkownika i hasło. Poprawką było nadanie uprawnienia AutoFill zarówno aplikacji, jak i rozszerzeniu.

**Czego nie sprawdzono:** paska podpowiedzi nad klawiaturą (symulator nie rejestruje danych logowania Hush), **rozszerzenia udostępniania** i **importu z Haseł Apple** (*Eksportuj dane do innej aplikacji*, iOS 26+): oba są zbudowane, mają testy jednostkowe i są zainstalowane na telefonie, ale jeszcze tam niewypróbowane. Sama aplikacja działa na prawdziwym iPhonie i znajduje Maca w sieci; nie uruchamiano jej na iPadzie.

**Zapisywanie i proponowanie haseł** (iOS 26.2+): gdy Hush jest dostawcą autouzupełniania, iOS proponuje zapisanie danych logowania wpisanych w witrynie lub aplikacji, a Hush może zaproponować silne hasło w formularzu rejestracji. Decyzja jest taka sama jak na Androidzie (nowe, zmienione albo to samo hasło). Ma testy jednostkowe; jeszcze niewypróbowane w Safari na telefonie.

**Wi-Fi i Bluetooth.** Sieć Wi-Fi pokazuje kod QR i przycisk **Połącz z tą siecią** (iOS najpierw pyta); dodaj sieć, skanując aparatem kod z routera. Gdy Hush jest otwarty, Mac lub PC może połączyć się z iPhone'em przez Bluetooth, jeśli nie mają wspólnej sieci. Żadnego z tych dwóch nie wypróbowano jeszcze na prawdziwym telefonie.

## Linux

Aplikacja GTK4 z ikoną w zasobniku, globalnymi skrótami i tymi samymi dwoma oknami wyboru: schowka i danych logowania. Hasła są wpisywane w pole i nigdy nie przechodzą przez schowek.

<div class="shots">
<figure>
<img src="/screens/linux-passwords.png" alt="Okno wyboru danych logowania Hush w Linuksie, zawężone do jednego wpisu przez tytuł okna" />
<figcaption>Wybór danych logowania, zawężony tytułem okna na wierzchu. Zrzut z automatycznego testu na maszynie z Linuksem w CI.</figcaption>
</figure>
</div>

**Co sprawdzono** automatycznie w GitHub Actions (Ubuntu, X11 z menedżerem okien): globalny skrót otwiera okno wyboru, Enter wpisuje hasło w aktywne pole, a fokus do niego wraca, Tab wpisuje nazwę użytkownika, Tab i hasło w dwóch polach, cyfra w wyborze schowka wkleja przez Ctrl+V, schowek nigdy nie zawierał hasła, a okno pojawia się w żądanym miejscu. Magazyn kluczy Secret Service przechodzi testy z portfelem KDE.

**Wi-Fi.** **Dodaj > Sieć Wi-Fi**, kod QR i **Dołącz** (przez NetworkManagera) oraz **Więcej > Importuj zapisane sieci**. `hushd` szuka Twojego telefonu przez Bluetooth (BlueZ), gdy nie mają wspólnej sieci. Prawdziwego połączenia i importu nie sprawdzono: maszyny CI nie mają Wi-Fi.

**Czego nie sprawdzono:** wpisywanie i skróty przez portale Wayland kompilują się, ale nigdy nie działały, bo wymagają prawdziwej sesji i Twojej zgody w oknie dialogowym. W Waylandzie kompozytor nie ujawnia pozycji kursora, więc okno otwiera się na środku u góry ekranu. GNOME i KeePassXC nie były testowane, ikona w zasobniku nie została sprawdzona na ekranie, a okno wyboru zabiera fokus i go oddaje, zamiast być bez aktywacji jak na macOS.

## Windows

Aplikacja w Ruście i Slint z ikoną w zasobniku, globalnymi skrótami (Ctrl+Alt+V wkleja najnowszy zdalny element, Ctrl+Alt+Shift+V otwiera wybór ze schowka, Ctrl+Alt+P wybór danych logowania) i tymi samymi dwoma oknami wyboru. Okno otwiera się pod kursorem tekstu bez zabierania fokusu, hasła są wpisywane i nigdy nie przechodzą przez schowek, a wszystko, co aplikacja skopiuje, jest wyłączone z historii schowka Windows.

<div class="shots">
<figure>
<img src="/screens/win-clips.png" alt="Okno wyboru ze schowka Hush w Windows" />
<figcaption>Wybór ze schowka w Windows, zrzut z automatycznego testu na maszynie z Windowsem w CI.</figcaption>
</figure>
<figure>
<img src="/screens/win-passwords.png" alt="Okno wyboru danych logowania Hush w Windows z ukrytymi hasłami" />
<figcaption>Wybór danych logowania. Enter wpisuje hasło, Tab wpisuje nazwę użytkownika, a potem hasło.</figcaption>
</figure>
</div>

**Co sprawdzono** na prawdziwej maszynie z Windowsem w GitHub Actions (Windows Server 2025, z Notatnikiem jako celem): wszystkie trzy skróty się rejestrują, okno otwiera się dokładnie pod kursorem i nigdy nie zabiera fokusu, wybór elementu wkleja go i przywraca Twój schowek, Enter wpisuje hasło bez dotykania schowka, Tab wpisuje nazwę użytkownika, Tab i hasło, skopiowane hasło jest oznaczone do pominięcia w historii schowka i czyszczone po czasie, a elementy tekstowe, obrazy i pliki wychodzą w poprawnych formatach. Przechodzi 56 sprawdzeń. Ten sam test znalazł przy okazji prawdziwy błąd: skopiowane hasła nie były czyszczone, co już naprawiono.

**Wi-Fi.** Strona Hasła ma **Dodaj sieć Wi-Fi** (z kodem QR i połączeniem) oraz **Importuj zapisane sieci Wi-Fi**, które czyta sieci znane Windowsowi. `hushd` szuka Twojego telefonu przez Bluetooth, gdy nie mają wspólnej sieci.

**Czego nie sprawdzono:** przeglądarek, aplikacji Electron, terminali i okien z podwyższonymi uprawnieniami jako celów; skalowania ekranu innego niż 100% i wielu monitorów; układów z AltGr i edytorów metod wprowadzania; klikania w menu zasobnika; wklejenia obrazu lub pliku do prawdziwej aplikacji; Windows 10 i ARM; podpisywania kodu.

## Android

Aplikacja w Kotlinie i Jetpack Compose (Material 3, w kolorach Twojej tapety) na tym samym silniku, z tymi samymi czterema kartami co na iPhonie, **usługą autouzupełniania** i **klawiaturą ze schowkiem**. Android pozwala aplikacji czytać schowek tylko wtedy, gdy jest na wierzchu, więc element wysyłasz przyciskiem wysyłania w Schowku; nie ma przechwytywania w tle.

**Już wkrótce w Google Play.** Do tego czasu zbudujesz ją z `apps/android`.

<div class="shots phones">
<figure><img src="/screens/pl/android-clips.png" alt="Schowek na Androidzie" /><figcaption>Elementy z innych urządzeń; obraz jest pobierany, gdy go otworzysz.</figcaption></figure>
<figure><img src="/screens/android-wifi.png" alt="Sieć Wi-Fi z kodem QR" /><figcaption>Sieć Wi-Fi, jej kod QR i przycisk połączenia.</figcaption></figure>
<figure><img src="/screens/android-save.png" alt="Systemowe okno proponujące zapisanie danych logowania w Hush" /><figcaption>Android proponuje zapisanie wpisanych danych logowania.</figcaption></figure>
</div>

**Co sprawdzono** w GitHub Actions na emulatorze Androida 14 z prawdziwym `hushd`: dołączenie ze zgodnymi kodami, elementy tekstowe i obrazy (pobierane na żądanie) i ich kopiowanie, zsynchronizowane hasła (ukryte, odsłonięte, skopiowane i wyczyszczone po 30 sekundach), dodanie danych logowania z kodem jednorazowym i sieci Wi-Fi, które docierają na komputer, kod QR sieci Wi-Fi odczytany z powrotem czytnikiem obrazów, okno wyboru autouzupełniania odpowiadające prawdziwemu formularzowi, systemowe okno **zapisu w Hush** po wysłaniu formularza, zmiana nazwy tożsamości, tryb ciemny i polski. Klucz bazy jest opakowany przez Android Keystore.

**Czego nie sprawdzono:** systemowej listy autouzupełniania (nigdy nie pojawia się na emulatorze CI), zapisu z prawdziwej przeglądarki lub aplikacji, klawiatury, sprawdzenia blokady ekranu przed odsłonięciem, odtwarzania z 24 słów, Bluetooth (opcjonalny w Ustawieniach; emulator go nie ma) i żadnego prawdziwego telefonu. Pełna tabela jest w `apps/android/README.md`.

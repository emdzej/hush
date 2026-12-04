# Aplikacje

Hush to usługa w tle (`hushd`) z wierszem poleceń oraz natywna aplikacja na każdą platformę, która dodaje globalne skróty i małe okna wyboru. Aplikacje są cienkie: synchronizacją i kryptografią zajmuje się usługa.

## macOS

Aplikacja w pasku menu (SwiftUI i AppKit) z globalnymi skrótami i oknem wyboru, które otwiera się **przy kursorze tekstu** w aplikacji, w której piszesz.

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

W oknie wyboru ↑ ↓ przesuwają, ↵ wybiera, esc zamyka, `1`–`9` wybierają wiersz, a pisanie wyszukuje. W wyborze danych logowania ↵ wpisuje hasło, ⇥ wpisuje nazwę użytkownika, Tab i hasło, ⌘U tylko nazwę użytkownika, ⌘R pokazuje zaznaczone hasło na 10 sekund, a ⌘C kopiuje je (schowek jest czyszczony po 30 sekundach).

### Zachowanie

- **Nigdy nie przejmuje fokusu.** Okno wyboru jest panelem bez aktywacji, więc aplikacja, w której pisałeś, pozostaje na wierzchu i zachowuje zaznaczenie.
- **Otwiera się tam, gdzie piszesz.** Pozycja kursora pochodzi z interfejsu Dostępności. Jeśli aplikacja jej nie udostępnia (niektóre terminale i aplikacje Electron), okno pojawia się przy aktywnym polu, a potem przy wskaźniku myszy.
- **Elementy się wkleja, hasła się wpisuje.** Element trafia do schowka, jest wklejany przez ⌘V, a poprzednia zawartość schowka wraca. Hasło jest wysyłane jako zdarzenia klawiszy i nigdy nie trafia do schowka.
- **Nie widać go na zrzutach ekranu.** Okno wyboru jest wyłączone z przechwytywania ekranu.

### Instalacja

```sh
cargo build --release
cd apps/macos && ./build-app.sh     # tworzy build/Hush.app z hushd i hush w środku
open build/Hush.app
```

Nadaj uprawnienie **Dostępność** w Ustawieniach systemowych > Prywatność i ochrona. Bez niego okno otwiera się przy wskaźniku myszy, elementy zostają w schowku do ręcznego wklejenia, a hasła nie mogą być wpisywane. Monitorowanie wejścia nie jest potrzebne. Aplikacja jest podpisana lokalnie (ad hoc), co wystarcza do uruchomienia na własnym Macu.

## iOS i iPadOS

Aplikacja SwiftUI z wbudowanym silnikiem w Ruście, rozszerzenie klawiatury ze schowkiem i dostawca AutoFill dla haseł. iOS nie ma globalnych skrótów i nie pozwala aplikacjom obserwować schowka w tle, więc na iOS wysyłasz przyciskiem, a wklejasz klawiaturą Hush.

<div class="shots phones">
<figure><img src="/screens/ios-first-run.png" alt="Ekran powitalny Hush: utwórz tożsamość lub dołącz do wykrytego urządzenia" /><figcaption>Pierwsze uruchomienie: utwórz tożsamość albo dołącz do urządzenia znalezionego w sieci.</figcaption></figure>
<figure><img src="/screens/ios-join-code.png" alt="Sześciocyfrowy kod widoczny podczas oczekiwania na zatwierdzenie" /><figcaption>Ten sam kod pojawia się na urządzeniu, które Cię zatwierdza.</figcaption></figure>
<figure><img src="/screens/ios-clips.png" alt="Lista elementów schowka z obrazem" /><figcaption>Elementy z Twoich pozostałych urządzeń; treść jest pobierana po otwarciu.</figcaption></figure>
<figure><img src="/screens/ios-password-detail.png" alt="Wpis z ukrytym hasłem" /><figcaption>Hasła są ukryte; skopiowane znikają ze schowka po 30 sekundach.</figcaption></figure>
<figure><img src="/screens/ios-devices.png" alt="Lista urządzeń z połączonym MacBookiem Pro" /><figcaption>Twoje urządzenia i stan połączenia.</figcaption></figure>
</div>

**Co sprawdzono:** aplikacja buduje się i działa w symulatorze iOS, znalazła Maca przez mDNS, dołączyła do niego z zgodnymi kodami po zatwierdzeniu, zsynchronizowała hasła i pobrała obraz na żądanie zaszyfrowanym połączeniem. Baza jest zaszyfrowana i leży we współdzielonym kontenerze App Group.

**Czego nie sprawdzono:** rozszerzenia klawiatury i AutoFill są zbudowane i osadzone, ale przetestowano tylko ich ścieżkę odczytu, nie włączano ich ani nie używano w innych aplikacjach. Dotknięcia takie jak kopiowanie, dodawanie, import i eksport są napisane, ale w symulatorze sterowano nimi argumentami uruchomienia, a nie ręcznie. Nie uruchamiano na prawdziwym urządzeniu ani na iPadzie. Współdzielenie sejfu z rozszerzeniami wymaga zespołu deweloperskiego w Xcode.

## Windows, Linux i Android

Windows i Linux uruchamiają już silnik i wiersz poleceń (testowane w CI). Natywne aplikacje powstają po stronie Linuksa; aplikacje na Windows i Androida nie zostały rozpoczęte. Linux z Waylandem będzie warstwą o ograniczonych możliwościach: kompozytor nie podaje aplikacjom pozycji kursora.

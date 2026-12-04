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

Aplikacja, rozszerzenie klawiatury ze schowkiem i dostawca AutoFill dla haseł są napisane i korzystają z silnika w Ruście przez wygenerowany interfejs Swift. **Nie zostały jeszcze zbudowane ani uruchomione.** iOS nie ma globalnych skrótów, więc punktami integracji są klawiatura i AutoFill.

## Windows, Linux i Android

Windows i Linux uruchamiają już silnik i wiersz poleceń (testowane w CI). Natywne aplikacje powstają po stronie Linuksa; aplikacje na Windows i Androida nie zostały rozpoczęte. Linux z Waylandem będzie warstwą o ograniczonych możliwościach: kompozytor nie podaje aplikacjom pozycji kursora.

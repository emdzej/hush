# Wycieczka po Hush

To przewodnik po codziennym używaniu Hush, od pierwszego urządzenia po odzyskiwanie po utracie wszystkiego. Każdy krok pokazuje aplikację, a odpowiednik z wiersza poleceń jest zwinięty pod spodem. Instalację znajdziesz w [Pierwszych krokach](/pl/guide/getting-started).

## 1. Zacznij na pierwszym urządzeniu

Otwórz Hush. Za pierwszym razem okno pokazuje ekran powitalny: nadaj tożsamości nazwę (zwykle własne imię; pozostałe urządzenia zobaczą ją przy dołączaniu) i wybierz **Utwórz tożsamość**.

Hush pokaże wtedy **24 słowa odzyskiwania, tylko raz**. Zapisz je na papierze; Hush nie zapisuje ich do pliku. Odtwarzają Twoją tożsamość, jeśli kiedykolwiek stracisz wszystkie urządzenia; nikt inny jej za Ciebie nie odzyska.

<div class="shots">
<figure><img src="/screens/mac-welcome.png" alt="Ekran powitalny Hush w macOS" /><figcaption>Ekran powitalny na Macu.</figcaption></figure>
<figure><img src="/screens/linux-welcome.png" alt="Ekran powitalny Hush w Linuksie" /><figcaption>To samo w Linuksie.</figcaption></figure>
</div>

<div class="shots phones">
<figure><img src="/screens/pl/ios-first-run.png" alt="Ekran powitalny Hush na iOS" /><figcaption>Na iPhonie: utwórz tożsamość albo dołącz do urządzenia, które już masz.</figcaption></figure>
</div>

::: details Z wiersza poleceń
```sh
hushd &
hush init --name "Alex"            # zapisz 24 słowa na papierze
```
:::


## 2. Dodaj drugie urządzenie

Na nowym urządzeniu wybierz **Dołącz do moich urządzeń**. Pobliskie tożsamości są wymienione z nazwy, z urządzeniem, na którym je znaleziono („Alex, przez MacBook Pro”); wybierz swoją. Oba urządzenia pokażą wtedy **ten sam 6-cyfrowy kod**: nowe, gdy czeka, a drugie w **Urządzenia**, gdzie je zatwierdzisz (**Zatwierdź**).

<div class="shots phones">
<figure><img src="/screens/pl/ios-join-code.png" alt="Kod dołączenia na nowym urządzeniu podczas oczekiwania" /><figcaption>Nowe urządzenie czeka i pokazuje swój kod.</figcaption></figure>
<figure><img src="/screens/pl/ios-devices.png" alt="Lista urządzeń po zatwierdzeniu" /><figcaption>Karta Urządzenia po zatwierdzeniu.</figcaption></figure>
</div>

<div class="shots">
<figure><img src="/screens/mac-window-devices.png" alt="Zatwierdzanie prośby o dołączenie w macOS" /><figcaption>Zatwierdź na urządzeniu, które już masz, tylko jeśli kod się zgadza.</figcaption></figure>
</div>

Zatwierdzaj tylko wtedy, gdy kody są identyczne, i potwierdź to na nowym urządzeniu. Inny kod oznacza, że coś stoi między urządzeniami, więc odrzuć tam prośbę, a na nowym urządzeniu odpowiedz **Nie**. Urządzenia w jednej sieci znajdują się same; przez VPN, np. Tailscale, wpisz adres drugiego urządzenia (strona **Urządzenia** pokazuje adresy tego urządzenia w sieci lokalnej i w Tailscale).

::: details Z wiersza poleceń
```text
$ hush join "MacBook Pro"             # albo adres: hush join 100.64.0.7:4433
This device shows the code

    847 045

The other device shows a code too. Approve there only if it is this one.
Does the other device show 847 045? [yes/no] yes

$ hush pending                        # na urządzeniu, któremu ufasz
847 045  iPhone  (2e019019aa31f0c7)
$ hush approve "847 045"
```
:::


## 3. Kopiuj tu, wklejaj tam

Kopiuj jak zwykle. Po chwili pozostałe urządzenia pokażą element na liście (strona **Schowek** w oknie), ale treść zostaje na miejscu, dopóki jej nie użyjesz. Z wiersza poleceń:

```text
$ hush clips
28bc95c7  1s ago  iPad         example.com/pricing  [on demand]
e74fc97c  2s ago  MacBook Pro  Renew the domain by the 15th
cd96f9d3  2s ago  iPad         Screenshot.png (42 KB)  [on demand]
6f8a81d4  3s ago  Pixel 9      Meeting moved to Thursday  [device offline]
```

`[on demand]` oznacza, że treść zostanie pobrana przy wklejaniu. `[device offline]` oznacza, że urządzenie, które ją ma, jest wyłączone lub nieosiągalne; wkleisz ją, gdy wróci.

W aplikacji na komputer skrót otwiera okno wyboru dokładnie tam, gdzie piszesz:

<div class="shots">
<figure><img src="/screens/mac-clips.png" alt="Wybór ze schowka w macOS" /><figcaption>macOS: okno otwiera się pod kursorem. Ikony chmury oznaczają treść pobieraną przy wklejeniu.</figcaption></figure>
<figure><img src="/screens/win-clips.png" alt="Wybór ze schowka w Windows" /><figcaption>Windows: to samo okno pod Ctrl+Alt+Shift+V.</figcaption></figure>
</div>

Na iPhonie dodaj klawiaturę **Hush Clips** w Ustawienia > Ogólne > Klawiatura > Klawiatury, a potem przełącz się na nią klawiszem globusa: ostatnie elementy pojawią się jako kafelki, a dotknięcie jednego wpisuje go. Aby wysłać coś z telefonu, udostępnij to do **Hush** z arkusza udostępniania dowolnej aplikacji; pójdzie, gdy tylko aplikacja Hush będzie otwarta.

Warto wiedzieć:

- Historia trwa domyślnie **24 godziny**. Przypnij element, by go zachować.
- Działają tekst, obrazy i pliki, do 100 MB każdy. Zapiszesz plik przez `hush paste --remote -o plik`.
- `hush secret` wysyła coś bez podglądu, co znika po 60 sekundach. Wpisz to po znaku zachęty albo przekaż potokiem; nigdy nie jest brane z wiersza poleceń, gdzie zobaczyłyby to inne programy i historia powłoki.
- To, co menedżer haseł oznaczy jako poufne, nigdy nie jest zapisywane (w macOS, Windowsie i KDE). Przy innych wrażliwych danych najpierw włącz **Wstrzymaj zapisywanie tego, co kopiuję** w Ustawieniach (albo `hush pause`).
- Element z innego urządzenia nigdy nie trafia do Twojego schowka, dopóki go nie wybierzesz.

<div class="shots phones">
<figure><img src="/screens/pl/ios-clips.png" alt="Schowek na iOS z obrazem w wierszu" /><figcaption>Na iPhonie otwórz element, aby go pobrać; obrazy są widoczne w liście.</figcaption></figure>
</div>

## 4. Hasła

Raz zaimportuj hasła:

- **Hasła Apple** (macOS / iOS 26+): **Eksportuj dane do innej aplikacji** → Hush. Dane logowania trafiają wprost, żaden plik nie powstaje.
- **Eksport CSV** z Haseł Apple lub innego menedżera: **Importuj z Haseł Apple (CSV)…** na stronie Hasła (albo `hush vault import hasla.csv`), a potem usuń plik: zawiera wszystkie hasła jawnym tekstem.

Potem używaj ich bez kopiowania:

<div class="shots">
<figure><img src="/screens/mac-passwords.png" alt="Wybór danych logowania w macOS" /><figcaption>Naciśnij skrót tam, gdzie się logujesz. Hasła pozostają ukryte.</figcaption></figure>
<figure><img src="/screens/win-passwords.png" alt="Wybór danych logowania w Windows" /><figcaption>Windows: Enter wpisuje hasło, Tab najpierw nazwę użytkownika.</figcaption></figure>
</div>

- **Enter** wpisuje hasło w pole. Jest wysyłane jako naciśnięcia klawiszy, więc nigdy nie dotyka schowka.
- **Tab** wpisuje nazwę użytkownika, Tab, a potem hasło.
- Lista zawęża się do witryny lub aplikacji, w której jesteś; wyczyść ten filtr, by zobaczyć wszystko. Gdy dopasowanie pochodzi tylko z tytułu okna, który może ustawić każda strona, pierwszy Enter tylko o tym mówi, a drugi wpisuje.
- Hush wpisuje tylko do okna, nad którym otworzył się wybór. Jeśli w trakcie wpisywania na wierzch wyjdzie inne okno, przerywa.
- Klawisze cyfr wybierają schowki; hasło nigdy nie jest wpisywane jednym klawiszem.
- **→** pokazuje pozostałe pola wpisu, na przykład obie części klucza API; **Enter** wpisuje wybrane. Zobacz [Klucze i inne poświadczenia](/pl/guide/passwords#klucze-i-inne-poswiadczenia).
- Aby pokazać lub skopiować, użyj klawiszy pokazania i kopiowania. Skopiowane hasło znika ze schowka po 30 sekundach.
- Na iPhonie włącz Hush w Ustawienia > Ogólne > Autouzupełnianie i hasła: pola logowania zaproponują dane z Hush po Face ID.

<div class="shots phones">
<figure><img src="/screens/pl/ios-passwords.png" alt="Lista haseł na iOS" /><figcaption>Lista na iPhonie.</figcaption></figure>
<figure><img src="/screens/pl/ios-password-detail.png" alt="Szczegóły wpisu z ukrytym hasłem" /><figcaption>Szczegóły: hasło ukryte, dopóki go nie odsłonisz.</figcaption></figure>
<figure><img src="/screens/pl/ios-passwords-dark.png" alt="Lista haseł w trybie ciemnym" /><figcaption>Tryb ciemny podąża za systemem.</figcaption></figure>
</div>

## 5. Twoje urządzenia

Strona **Urządzenia** pokazuje wszystkie urządzenia tożsamości i to, czy są połączone. **Ustawienia → Tożsamość** zmienia nazwę tożsamości; każde urządzenie ją przejmie.

<div class="shots">
<figure><img src="/screens/mac-window-settings.png" alt="Ustawienia w macOS z nazwą tożsamości" /><figcaption>Ustawienia na Macu: nazwa tożsamości, wstrzymywanie, skróty.</figcaption></figure>
</div>

Aby wycofać urządzenie, które zgubiłeś lub sprzedałeś, wybierz przy nim **Usuń…**. Pozostałe urządzenia przestają mu ufać, a hasła przechodzą na nowy klucz, którego ono nie dostanie. Jeśli znów połączy się z siecią, skasuje swoje hasła i schowek; urządzenie w cudzych rękach może tego nie zrobić, więc po utracie urządzenia zmień też ważne hasła.

::: details Z wiersza poleceń
```text
$ hush devices
MacBook Pro          19d00a02a1b4c2e8  (this device)
iPad                 7c0e4b9a55d1f3a6
$ hush remove iPad
$ hush rename "Alex"
```
:::


## 6. Kopia zapasowa i odzyskiwanie

Twoje komputery codziennie zapisują kopię haseł i trzymają siedem ostatnich. Otworzą ją tylko 24 słowa, więc można ją trzymać na wspólnym dysku albo pendrivie. Gdzie trafiają, opisuje [Kopie zapasowe](/pl/guide/identity#kopie-zapasowe). Możesz też wyeksportować plik zaszyfrowany frazą: **Eksportuj zaszyfrowaną kopię…** na stronie Hasła (albo `hush vault export kopia.hush`).

Jeśli skonfigurujesz nowe urządzenie 24 słowami, gdy inne Twoje urządzenie wciąż działa, dostanie od niego wszystko z powrotem. Jeśli stracisz **wszystkie** urządzenia, potrzebujesz 24 słów i kopii. Na świeżej instalacji wybierz **Nie mam już żadnego urządzenia**, wpisz słowa, a potem **Importuj kopię Hush…**.

::: details Z wiersza poleceń
```sh
hush restore                              # pyta o 24 słowa
hush restore-backup "Hush backup 2026-12-05 1430.hushbackup"
hush vault import-encrypted kopia.hush    # eksport zaszyfrowany frazą
```
:::

Same słowa odtwarzają tożsamość, nie dane, bo żaden serwer nie trzyma kopii.

## 7. Gdy coś nie działa

| Objaw | Co spróbować |
|---|---|
| Nowe urządzenie nie widzi drugiego | Oba muszą być w tej samej sieci. Przez VPN użyj `hush join <adres>` i `hush peer add <adres>`. Sprawdź, czy zapora przepuszcza port Hush. |
| Kody się nie zgadzają | Odrzuć prośbę i zacznij od nowa. |
| Element ma `[device offline]` | Urządzenie, które go skopiowało, jest wyłączone lub nieosiągalne. Wkleisz go, gdy wróci. |
| Skrót nic nie robi w macOS | Nadaj uprawnienie Dostępność w Ustawieniach systemowych, inaczej okno otwiera się przy wskaźniku i nie może wklejać. |
| Nic się nie zapisuje | Możliwe, że wstrzymałeś zapisywanie: wyłącz je w Ustawieniach (albo `hush resume`). |

Dalej: [Aplikacje](/pl/guide/apps) ze skrótami każdej platformy i tym, co sprawdzono, oraz [Bezpieczeństwo](/pl/guide/security) o ochronie danych.

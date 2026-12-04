# Wycieczka po Hush

To przewodnik po codziennym używaniu Hush, od pierwszego urządzenia po odzyskiwanie po utracie wszystkiego. Każdy krok pokazuje, co zobaczysz i co wpisać. Instalację znajdziesz w [Pierwszych krokach](/pl/guide/getting-started).

## 1. Zacznij na pierwszym urządzeniu

Uruchom usługę w tle i utwórz tożsamość:

```sh
hushd &
hush init
```

`hush init` wypisuje **24 słowa odzyskiwania, tylko raz**. Zapisz je na papierze albo dodaj `--save <plik>`, żeby zapisać je też do nowego pliku dostępnego tylko dla Ciebie (w aplikacjach na tym samym ekranie jest przycisk Zapisz do pliku). Odtwarzają Twoją tożsamość, jeśli kiedykolwiek stracisz wszystkie urządzenia; nikt inny jej za Ciebie nie odzyska. Na telefonie ten sam wybór jest na ekranie powitalnym:

<div class="shots phones">
<figure><img src="/screens/ios-first-run.png" alt="Ekran powitalny Hush na iOS" /><figcaption>Na iPhonie: utwórz tożsamość albo dołącz do urządzenia, które już masz.</figcaption></figure>
</div>

## 2. Dodaj drugie urządzenie

Na nowym urządzeniu poproś o dołączenie. Oba urządzenia pokażą wtedy **ten sam 6-cyfrowy kod**:

```text
$ hush join laptop
Check that the other device shows this code, then approve it there:

    847 045
```

Na urządzeniu, któremu już ufasz:

```text
$ hush pending
847 045  iPhone  (2e019019aa31f0c7)
  approve only if this exact code is shown on that device: hush approve "847 045"

$ hush approve "847 045"
approved
```

<div class="shots phones">
<figure><img src="/screens/ios-join-code.png" alt="Kod dołączenia na nowym urządzeniu podczas oczekiwania" /><figcaption>Nowe urządzenie czeka i pokazuje swój kod.</figcaption></figure>
<figure><img src="/screens/ios-devices.png" alt="Lista urządzeń po zatwierdzeniu" /><figcaption>Po zatwierdzeniu oba urządzenia są połączone.</figcaption></figure>
</div>

Zatwierdzaj tylko wtedy, gdy kody są identyczne. Inny kod oznacza, że coś stoi między urządzeniami, więc odrzuć prośbę. Urządzenia w jednej sieci znajdują się same; przez VPN, np. Tailscale, dołącz podając adres (`hush join 100.64.0.7:4433`), a po drugiej stronie użyj `hush peer add`.

## 3. Kopiuj tu, wklejaj tam

Kopiuj jak zwykle. Po chwili pozostałe urządzenia pokażą element na liście, ale treść zostaje na miejscu, dopóki jej nie użyjesz:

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

Na iPhonie dodaj klawiaturę **Hush Clips** w Ustawienia > Ogólne > Klawiatura > Klawiatury, a potem przełącz się na nią klawiszem globusa: ostatnie elementy pojawią się jako kafelki, a dotknięcie jednego wpisuje go. Hasła na iPhonie skopiujesz z aplikacji; integracja AutoFill z innymi aplikacjami jest zbudowana, ale jeszcze niezweryfikowana (zobacz [Aplikacje](/pl/guide/apps)).

Warto wiedzieć:

- Historia trwa domyślnie **24 godziny**. Przypnij element (`hush pin <id>`), by go zachować.
- Działają tekst, obrazy i pliki, do 100 MB każdy. Zapiszesz plik przez `hush paste --remote -o plik`.
- `hush secret "tok_abc"` wysyła coś bez podglądu, co znika po 60 sekundach.
- W macOS to, co menedżer haseł oznaczy jako poufne, nigdy nie jest zapisywane. Gdzie indziej uruchom `hush pause` przed pracą z wrażliwymi danymi i `hush resume` po niej.
- Element z innego urządzenia nigdy nie trafia do Twojego schowka, dopóki go nie wybierzesz.

<div class="shots phones">
<figure><img src="/screens/ios-clips.png" alt="Schowek na iOS z obrazem w wierszu" /><figcaption>Na iPhonie otwórz element, aby go pobrać; obrazy są widoczne w liście.</figcaption></figure>
</div>

## 4. Hasła

Raz zaimportuj hasła z eksportu aplikacji Hasła Apple (albo z CSV innego menedżera):

```sh
hush vault import hasla.csv
rm hasla.csv            # plik zawiera wszystkie hasła jawnym tekstem
```

Potem używaj ich bez kopiowania:

<div class="shots">
<figure><img src="/screens/mac-passwords.png" alt="Wybór danych logowania w macOS" /><figcaption>Naciśnij skrót tam, gdzie się logujesz. Hasła pozostają ukryte.</figcaption></figure>
<figure><img src="/screens/win-passwords.png" alt="Wybór danych logowania w Windows" /><figcaption>Windows: Enter wpisuje hasło, Tab najpierw nazwę użytkownika.</figcaption></figure>
</div>

- **Enter** wpisuje hasło w pole. Jest wysyłane jako naciśnięcia klawiszy, więc nigdy nie dotyka schowka.
- **Tab** wpisuje nazwę użytkownika, Tab, a potem hasło.
- Lista zawęża się do witryny lub aplikacji, w której jesteś; wyczyść ten filtr, by zobaczyć wszystko.
- Aby pokazać lub skopiować, użyj klawiszy pokazania i kopiowania. Skopiowane hasło znika ze schowka po 30 sekundach.

<div class="shots phones">
<figure><img src="/screens/ios-passwords.png" alt="Lista haseł na iOS" /><figcaption>Lista na iPhonie.</figcaption></figure>
<figure><img src="/screens/ios-password-detail.png" alt="Szczegóły wpisu z ukrytym hasłem" /><figcaption>Szczegóły: hasło ukryte, dopóki go nie odsłonisz.</figcaption></figure>
<figure><img src="/screens/ios-passwords-dark.png" alt="Lista haseł w trybie ciemnym" /><figcaption>Tryb ciemny podąża za systemem.</figcaption></figure>
</div>

## 5. Twoje urządzenia

```text
$ hush devices
MacBook Pro          19d00a02a1b4c2e8  (this device)
iPad                 7c0e4b9a55d1f3a6
```

Aby wycofać urządzenie, które zgubiłeś lub sprzedałeś:

```sh
hush remove iPad
```

Pozostałe urządzenia przestają mu ufać, a hasła przechodzą na nowy klucz, którego ono nie dostanie. Zachowuje to, co zdążyło zsynchronizować, więc po utracie urządzenia zmień też ważne hasła.

## 6. Kopia zapasowa i odzyskiwanie

Kopia to plik zaszyfrowany frazą. Rób ją od czasu do czasu:

```sh
hush vault export kopia.hush
```

Jeśli stracisz **wszystkie** urządzenia, potrzebujesz 24 słów i kopii:

```sh
hush restore                              # pyta o 24 słowa
hush vault import-encrypted kopia.hush
```

Same słowa odtwarzają tożsamość, nie dane, bo żaden serwer nie trzyma kopii.

## 7. Gdy coś nie działa

| Objaw | Co spróbować |
|---|---|
| Nowe urządzenie nie widzi drugiego | Oba muszą być w tej samej sieci. Przez VPN użyj `hush join <adres>` i `hush peer add <adres>`. Sprawdź, czy zapora przepuszcza port Hush. |
| Kody się nie zgadzają | Odrzuć prośbę i zacznij od nowa. |
| Element ma `[device offline]` | Urządzenie, które go skopiowało, jest wyłączone lub nieosiągalne. Wkleisz go, gdy wróci. |
| Skrót nic nie robi w macOS | Nadaj uprawnienie Dostępność w Ustawieniach systemowych, inaczej okno otwiera się przy wskaźniku i nie może wklejać. |
| Nic się nie zapisuje | Możliwe, że wstrzymałeś zapisywanie: uruchom `hush resume`. |

Dalej: [Aplikacje](/pl/guide/apps) ze skrótami każdej platformy i tym, co sprawdzono, oraz [Bezpieczeństwo](/pl/guide/security) o ochronie danych.

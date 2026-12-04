# Pierwsze kroki

Hush jest na razie usługą w tle (`hushd`) i wierszem poleceń (`hush`). Aplikacje i globalne skróty dopiero powstają.

## Budowanie

```sh
git clone https://github.com/emdzej/hush && cd hush
cargo build --release
```

W `target/release/` pojawią się `hushd` i `hush`.

## Pierwsze urządzenie

```sh
hushd &
hush init --name "Twoje imię"
```

`hush init` wypisuje 24-wyrazową frazę odzyskiwania **tylko raz**. Zapisz ją albo zachowaj w pliku: `hush init --save <plik>`; bez niej nikt nie odzyska Twoich danych.

## Dodawanie drugiego urządzenia

Na nowym urządzeniu:

```sh
hushd &
hush discover          # lista urządzeń Hush w sieci
hush join laptop       # wypisuje 6-cyfrowy kod
```

Na urządzeniu, któremu już ufasz:

```sh
hush pending           # pokazuje ten sam kod i nazwę urządzenia
hush approve "123 456"
```

Zatwierdź tylko wtedy, gdy kody na obu ekranach są identyczne. Jeśli urządzenia nie są w jednej sieci (np. przez Tailscale), użyj adresu: `hush join 100.64.0.7:4433`, a po drugiej stronie `hush peer add <adres>`.

## Schowek

```sh
hush send "https://example.com"     # albo: echo hi | hush send
hush clips                          # ostatnie elementy ze wszystkich urządzeń
hush paste --remote                 # najnowszy element z innego urządzenia
hush paste --remote --copy          # ...i wstaw do tego schowka
hush secret "tok_abc123"            # bez podglądu, znika po 60 sekundach
hush send --file raport.pdf         # obrazy i inne pliki też (do 100 MB)
hush paste --remote -o raport.pdf   # zapisz plik lub obraz zamiast wypisywać
hush pause                          # przestań zapisywać lokalne kopie
```

Kopie z tego urządzenia są zapisywane i zapowiadane automatycznie. Treść jest przesyłana dopiero przy wklejeniu.

## Hasła

```sh
hush vault import hasla.csv         # eksport z Haseł Apple; potem usuń plik
hush vault list
hush vault get github -p            # tylko hasło
hush vault add "Przykład" --url https://example.com --user ja
hush vault export kopia.hush        # zaszyfrowane frazą
```

## Usuwanie urządzenia i odzyskiwanie

```sh
hush remove tablet        # nazwa lub początek klucza, z `hush devices`
```

Żadne z Twoich urządzeń nie ufa już usuniętemu, a nowe hasła używają świeżego klucza, którego ono nie dostanie. Zachowuje to, co zdążyło zsynchronizować, więc po utracie urządzenia usuń je i zmień ważne hasła.

Jeśli stracisz **wszystkie** urządzenia, potrzebujesz dwóch rzeczy: 24-wyrazowej frazy odzyskiwania i kopii zrobionej przez `hush vault export`.

```sh
hush restore                           # pyta o 24 słowa; ta sama tożsamość co wcześniej
hush vault import-encrypted kopia.hush
```

Sama fraza odtwarza tożsamość, nie dane, bo żaden serwer nie przechowuje kopii.

## Aplikacje

Na macOS jest aplikacja w pasku menu z globalnymi skrótami i oknami wyboru przy kursorze; zobacz [Aplikacje](/pl/guide/apps). Wszystko powyższe działa też z wiersza poleceń w macOS, Linuksie i Windowsie.

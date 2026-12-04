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
hush init
```

`hush init` wypisuje 24-wyrazową frazę odzyskiwania **tylko raz**. Zapisz ją; bez niej nikt nie odzyska Twoich danych.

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

## Jeszcze nie

Globalne skróty i okna wyboru, aplikacje natywne, usuwanie urządzeń, obrazy i pliki, wpisywanie haseł w pola oraz natywne magazyny kluczy w Windows i Linuksie. Aktualną listę znajdziesz w [README](https://github.com/emdzej/hush#readme).

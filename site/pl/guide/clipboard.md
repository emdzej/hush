# Schowek

Skróty wklejają ostatni element z dowolnego urządzenia albo otwierają listę ostatnich kopii w miejscu, w którym piszesz.

## Synchronizacja w dwóch krokach

1. **Zapowiedź:** każda kopia wysyła do Twoich urządzeń mały podpisany rekord: typ, rozmiar, czas, źródło, suma kontrolna i opcjonalny podgląd.
2. **Pobranie:** treść jest przesyłana dopiero przy wklejeniu lub wyborze i sprawdzana względem sumy kontrolnej.

## Przechowywanie

Historia jest trzymana domyślnie przez **24 godziny** (do zmiany). Przypięte elementy zostają. Obsługiwane są tekst, obrazy i pliki; element może mieć domyślnie do 100 MB, a duża treść jest przesyłana kawałkami po 4 MiB.

Elementy oznaczone przez aplikację jako poufne, przejściowe lub generowane automatycznie (robi tak większość menedżerów haseł) nigdy nie są zapisywane: w macOS przez typy schowka, w Windowsie przez formaty „wyklucz z monitorowania i historii”, na Linuksie przez wskazówkę hasła KDE. Hasła kopiowane przez sam Hush mają te same oznaczenia, więc menedżery schowka i schowki w chmurze je pomijają, i znikają po 30 sekundach. Przy innych wrażliwych danych użyj `hush pause`. To, co wyślesz przez `hush secret` (wpisane po znaku zachęty albo przekazane potokiem), nie ma podglądu i wygasa po 60 sekundach.

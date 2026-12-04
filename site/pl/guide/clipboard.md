# Schowek

Skróty wklejają ostatni element z dowolnego urządzenia albo otwierają listę ostatnich kopii w miejscu, w którym piszesz.

## Synchronizacja w dwóch krokach

1. **Zapowiedź:** każda kopia wysyła do Twoich urządzeń mały podpisany rekord: typ, rozmiar, czas, źródło, suma kontrolna i opcjonalny podgląd.
2. **Pobranie:** treść jest przesyłana dopiero przy wklejeniu lub wyborze i sprawdzana względem sumy kontrolnej.

## Przechowywanie

Historia jest trzymana domyślnie przez **24 godziny** (do zmiany). Przypięte elementy zostają. Obsługiwane są tekst, obrazy i pliki; element może mieć domyślnie do 100 MB, a duża treść jest przesyłana kawałkami po 4 MiB.

W macOS elementy oznaczone przez aplikację jako poufne, przejściowe lub generowane automatycznie (robi tak większość menedżerów haseł) nigdy nie są zapisywane. Inne platformy nie odczytują jeszcze tych flag, więc przy wrażliwych danych użyj `hush pause`. To, co wyślesz przez `hush secret`, nie ma podglądu i wygasa po 60 sekundach.

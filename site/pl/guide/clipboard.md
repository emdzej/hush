# Schowek

Skróty wklejają ostatni element z dowolnego urządzenia albo otwierają listę ostatnich kopii w miejscu, w którym piszesz.

## Synchronizacja w dwóch krokach

1. **Zapowiedź:** każda kopia wysyła do Twoich urządzeń mały podpisany rekord: typ, rozmiar, czas, źródło, suma kontrolna i opcjonalny podgląd.
2. **Pobranie:** treść jest przesyłana dopiero przy wklejeniu lub wyborze i sprawdzana względem sumy kontrolnej.

## Przechowywanie

Historia jest trzymana domyślnie przez **24 godziny** (do zmiany). Przypięte elementy zostają. Obsługiwane są tekst, obrazy i pliki; pliki mają limit (domyślnie 100 MB).

Elementy oznaczone jako poufne przez aplikację, która je skopiowała (robi tak większość menedżerów haseł), nigdy nie są zapisywane. Możesz też wykluczyć wybrane aplikacje.

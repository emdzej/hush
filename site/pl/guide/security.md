# Bezpieczeństwo

- **Klucze** są w magazynie systemu (Pęk kluczy, Windows Hello/DPAPI, Secret Service, Android Keystore), nieeksportowalne tam, gdzie pozwala na to sprzęt.
- **Dane na dysku** to baza SQLCipher; jej klucz wydaje magazyn systemu.
- **Rekordy są podpisane** przez urządzenie, które je zapisało. Niesparowane lub usunięte urządzenia nie mogą wstrzykiwać danych.
- **Odblokowanie:** przy każdym użyciu, po bezczynności (domyślnie 5 minut na komputerze) albo do odwołania (opcja, osobno dla każdego urządzenia).
- **Odzyskiwanie** to 24-wyrazowy klucz. Nie ma odzyskiwania po stronie serwera.

## Ograniczenia

Skradzione odblokowane urządzenie lub przejęty system operacyjny łamią ten model. Hush zmniejsza ekspozycję, ale jej nie usuwa.

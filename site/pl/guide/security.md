# Bezpieczeństwo

- **Klucze** są w magazynie systemu (Pęk kluczy na urządzeniach Apple, Secret Service na Linuksie, Android Keystore), nieeksportowalne tam, gdzie pozwala na to sprzęt. Windows nie ma jeszcze natywnego magazynu: klucze są w pliku, który może czytać tylko Twój użytkownik, dopóki magazyn DPAPI nie będzie gotowy.
- **Dane na dysku** to baza SQLCipher; jej klucz wydaje magazyn systemu.
- **Rekordy są podpisane** przez urządzenie, które je zapisało. Niesparowane lub usunięte urządzenia nie mogą wstrzykiwać danych.
- **Odblokowanie:** przy każdym użyciu, po bezczynności (domyślnie 5 minut na komputerze) albo do odwołania (opcja, osobno dla każdego urządzenia).
- **Odzyskiwanie** to 24-wyrazowy klucz. Nie ma odzyskiwania po stronie serwera.
- **Bluetooth** przenosi to samo szyfrowane, uwierzytelnione połączenie co Wi-Fi. Każdy w pobliżu widzi, że jest tam urządzenie Hush, ale nie czyje: token, który podaje, pochodzi od klucza Twojej tożsamości i zmienia się co 15 minut, a sprawdzić go mogą tylko Twoje urządzenia.

## Ograniczenia

Skradzione odblokowane urządzenie lub przejęty system operacyjny łamią ten model. Hush zmniejsza ekspozycję, ale jej nie usuwa.

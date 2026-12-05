# Bezpieczeństwo

- **Klucze** są w magazynie systemu (Pęk kluczy na urządzeniach Apple, Secret Service na Linuksie, Android Keystore), nieeksportowalne tam, gdzie pozwala na to sprzęt. Na Windowsie klucze są szyfrowane przez DPAPI kluczem Twojego konta, więc pliki są bezużyteczne dla innego konta i na innym komputerze; klucze zapisane przez starsze wersje są zabezpieczane przy pierwszym odczycie.
- **Dane na dysku** to baza SQLCipher; jej klucz wydaje magazyn systemu.
- **Rekordy są podpisane** przez urządzenie, które je zapisało. Niesparowane lub usunięte urządzenia nie mogą wstrzykiwać danych.
- **Żadne urządzenie nie ma klucza tożsamości.** Powstaje z 24 słów, gdy tworzysz lub odtwarzasz tożsamość, i zostaje porzucony. Urządzenia ręczą za urządzenia, które zatwierdziły; usunięte urządzenie nie może już zatwierdzać, usuwać ani zapisywać.
- **Usunięcie** rozpoczyna nowy klucz sejfu, zapieczętowany osobno dla każdego pozostałego urządzenia. Usunięte urządzenie, które znów się połączy, kasuje swoje hasła i schowek.
- **Kopie zapasowe** są zapieczętowane kluczem pochodzącym z 24 słów: każde urządzenie może je zapisać, otworzą je tylko te słowa.
- **Blokada.** Na Macu silnik blokuje się po 5 minutach bez użycia. Wtedy pokazanie hasła lub kodu jednorazowego, eksport, usunięcie hasła, zatwierdzenie urządzenia i usunięcie urządzenia najpierw proszą o Touch ID albo hasło logowania. Silnik prosi o nie sam, więc inny program na Twoim Macu nie może tego pominąć: może tylko wywołać okno z prośbą. `hush lock` albo **Zablokuj hasła** w menu blokuje od razu. Aplikacja na Androida prosi o blokadę ekranu, zanim pokaże lub skopiuje hasło. Pozostałe aplikacje jeszcze nie pytają.
- **Odzyskiwanie** to 24-wyrazowy klucz. Nie ma odzyskiwania po stronie serwera.
- **Bluetooth** przenosi to samo szyfrowane, uwierzytelnione połączenie co Wi-Fi. Każdy w pobliżu widzi, że jest tam urządzenie Hush, ale nie czyje: token, który podaje, pochodzi od klucza Twojej tożsamości i zmienia się co 15 minut, a sprawdzić go mogą tylko Twoje urządzenia.

## Ograniczenia

Skradzione odblokowane urządzenie lub przejęty system operacyjny łamią ten model. Hush zmniejsza ekspozycję, ale jej nie usuwa.

Usunięte urządzenie, które pozostaje offline, zachowuje to, co zdążyło zsynchronizować: zmień ważne hasła. Skradzione urządzenie może też usunąć urządzenie, które je usunęło, jeśli dotrze do urządzenia, które jeszcze nie wie o jego usunięciu. Oba są wtedy poza siecią, a rozstrzyga to fraza odzyskiwania (`hush remove <urządzenie> --with-phrase`). To odmowa usługi; skradzione urządzenie nigdy nie zyskuje przez to dostępu.

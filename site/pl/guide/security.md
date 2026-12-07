# Bezpieczeństwo

- **Klucze** są w magazynie systemu (Pęk kluczy na urządzeniach Apple, Secret Service na Linuksie, Android Keystore), nieeksportowalne tam, gdzie pozwala na to sprzęt. Na Windowsie klucze są szyfrowane przez DPAPI kluczem Twojego konta, więc pliki są bezużyteczne dla innego konta i na innym komputerze; klucze zapisane przez starsze wersje są zabezpieczane przy pierwszym odczycie.
- **Dane na dysku** to baza SQLCipher; jej klucz wydaje magazyn systemu.
- **Rekordy są podpisane** przez urządzenie, które je zapisało. Niesparowane lub usunięte urządzenia nie mogą wstrzykiwać danych.
- **Żadne urządzenie nie ma klucza tożsamości.** Powstaje z 24 słów, gdy tworzysz lub odtwarzasz tożsamość, i zostaje porzucony. Urządzenia ręczą za urządzenia, które zatwierdziły; usunięte urządzenie nie może już zatwierdzać, usuwać ani zapisywać.
- **Usunięcie** rozpoczyna nowy klucz sejfu, zapieczętowany osobno dla każdego pozostałego urządzenia. Usunięte urządzenie, które znów się połączy, kasuje swoje hasła i schowek.
- **Kopie zapasowe** są zapieczętowane kluczem pochodzącym z 24 słów: każde urządzenie może je zapisać, otworzą je tylko te słowa.
- **Blokada.** Na komputerze silnik blokuje się po 5 minutach bez użycia. Wtedy pokazanie hasła lub kodu jednorazowego, wpisanie hasła, eksport, usunięcie hasła, zatwierdzenie urządzenia i usunięcie urządzenia najpierw pytają o Ciebie: Touch ID albo hasło logowania na Macu, Windows Hello na Windowsie, Twoje hasło przez polkit na Linuksie. Silnik pyta sam, więc inny program nie może tego pominąć: może tylko wywołać okno z prośbą. `hush lock` albo **Zablokuj hasła** w menu Maca blokuje od razu. Na Linuksie blokada potrzebuje reguły polkit, instalowanej przez `install.sh --lock`; bez niej silnik ostrzega i zostaje odblokowany.
- **Telefony** proszą o Face ID, kod albo blokadę ekranu, zanim pokażą lub skopiują hasło, oraz przed eksportem, zatwierdzeniem i usunięciem urządzenia; na iPhonie jedna odpowiedź wystarcza na 5 minut, dopóki Hush jest na ekranie. Android mówi, gdy telefon nie ma blokady ekranu, bo wtedy nie ma o co zapytać.
- **Najpierw pyta.** Zatwierdzenie dołączenia podaje nazwę urządzenia i jego kod i pyta jeszcze raz; przycisk nigdy nie przesuwa się pod kursor. Usunięcie urządzenia i usunięcie hasła też najpierw pytają.
- **Wpisywanie hasła.** Okna wyboru wpisują tylko do okna, nad którym się otworzyły: gdy na wierzch wyjdzie inne okno, przerywają. Login dopasowany tylko po tytule okna wymaga drugiego naciśnięcia, a sama cyfra wybiera schowki, nigdy hasła.
- **Na ekranie.** Gdy widać hasło, kod jednorazowy, kod QR sieci Wi-Fi albo słowa odzyskiwania, okno jest wyłączone ze zrzutów i nagrywania ekranu. Kod QR sieci Wi-Fi pojawia się tylko na Twoją prośbę.
- **Schowek.** Hasła kopiowane przez Hush są oznaczone tak, by menedżery schowka i schowki w chmurze je pomijały, i znikają po 30 sekundach.
- **Odzyskiwanie** to 24-wyrazowy klucz. Nie ma odzyskiwania po stronie serwera.
- **Bluetooth** przenosi to samo szyfrowane, uwierzytelnione połączenie co Wi-Fi. Każdy w pobliżu widzi, że jest tam urządzenie Hush, ale nie czyje: token, który podaje, pochodzi od klucza Twojej tożsamości i zmienia się co 15 minut, a sprawdzić go mogą tylko Twoje urządzenia.

## Ograniczenia

Skradzione odblokowane urządzenie lub przejęty system operacyjny łamią ten model. Hush zmniejsza ekspozycję, ale jej nie usuwa.

Usunięte urządzenie, które pozostaje offline, zachowuje to, co zdążyło zsynchronizować: zmień ważne hasła. Skradzione urządzenie może też usunąć urządzenie, które je usunęło, jeśli dotrze do urządzenia, które jeszcze nie wie o jego usunięciu. Oba są wtedy poza siecią, a rozstrzyga to fraza odzyskiwania (`hush remove <urządzenie> --with-phrase`). To odmowa usługi; skradzione urządzenie nigdy nie zyskuje przez to dostępu.

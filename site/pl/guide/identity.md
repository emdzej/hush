# Tożsamość i urządzenia

**Tożsamość** powstaje na pierwszym urządzeniu. To klucz główny wyprowadzony z 24-wyrazowego **klucza odzyskiwania**, pokazywanego tylko raz. Klucz główny podpisuje certyfikat pierwszego urządzenia i zostaje porzucony: żadne urządzenie go nie przechowuje. Każde kolejne urządzenie dostaje certyfikat od urządzenia, które je zatwierdziło, więc Twoje urządzenia ręczą za siebie nawzajem.

## Nazwa

Przy tworzeniu tożsamości nadajesz jej nazwę, zwykle własne imię. Urządzenia, które chcą dołączyć, pokazują pobliskie tożsamości pod tą nazwą, a pod spodem urządzenie, na którym ją znaleziono („Alex, przez MacBook Pro”), więc wiesz, do czego dołączasz. Nazwę podpisuje jedno z Twoich urządzeń, więc urządzenie spoza Twojej tożsamości nie może jej podrobić.

Zmienisz ją w **Ustawienia → Tożsamość** na dowolnym urządzeniu albo poleceniem `hush rename "Nowa nazwa"`; pozostałe urządzenia przejmą ją przy następnym połączeniu. Każde urządzenie nosi nazwę komputera lub telefonu (nazwę systemową) i zmienia ją razem z nią.

## Dodawanie urządzenia

1. Nowe urządzenie prosi o dołączenie i pokazuje krótki kod.
2. Dowolne zaufane urządzenie pokazuje ten sam kod i prosi o zatwierdzenie.
3. Zatwierdzenie zawsze wymaga ponownego uwierzytelnienia.
4. Nowe urządzenie prosi, by potwierdzić kod także na nim. Dołącza dopiero wtedy, więc urządzenie udające Twoje nie wciągnie go do własnej sieci.

Pierwsze urządzenie nie musi być potem włączone. W jednej sieci może współistnieć wiele tożsamości; nigdy nie widzą swoich danych.

Nowe urządzenie dostaje własną kopię każdego klucza sejfu, zapieczętowaną kluczem, który ma tylko ono. Nic, co jest przesyłane przy dołączaniu, nie wystarcza, by działać jako tożsamość.

## Usuwanie urządzenia

**Usuń** na stronie Urządzenia (albo `hush remove <urządzenie>`) najpierw pyta, potem sprawia, że pozostałe urządzenia przestają mu ufać, i rozpoczyna nowy klucz sejfu, którego usunięte urządzenie nie otrzyma. Urządzenia, które były offline, nadrobią zmiany przy następnym połączeniu. Od tej chwili usunięte urządzenie nie może zatwierdzić, usunąć ani zapisać niczego, co przyjmą Twoje urządzenia.

Gdy usunięte urządzenie znów połączy się z siecią, kasuje swoje hasła i schowek. Urządzenie w cudzych rękach może się już nigdy nie połączyć, więc po jego utracie zmień też ważne hasła.

Jeśli dwa urządzenia usuną się nawzajem (na przykład skradziony laptop usunie telefon, który go usunął), oba są poza siecią, dopóki nie rozstrzygniesz tego frazą odzyskiwania. Każda aplikacja mówi, kiedy tak się stało: usuń w niej urządzenie, któremu już nie ufasz, i wpisz 24 słowa, gdy o nie poprosi, albo uruchom `hush remove <urządzenie> --with-phrase`. Drugie urządzenie wraca.

## Odtwarzanie urządzenia z frazy odzyskiwania

`hush restore` na świeżym urządzeniu odtwarza tożsamość z 24 słów. Gdy dotrze do któregoś z Twoich pozostałych urządzeń, te je rozpoznają, wpuszczą z powrotem i zapieczętują mu klucze sejfu, więc dostanie wszystko bez zatwierdzania. Jeśli nie zostało żadne inne urządzenie, przywróć hasła z [kopii zapasowej](#kopie-zapasowe).

## Kopie zapasowe

Hush codziennie zapisuje kopię haseł na każdym urządzeniu, komputerach i telefonach, i trzyma siedem ostatnich. Każde urządzenie może ją zapisać, ale otworzy ją tylko fraza odzyskiwania: klucz, którym jest zapieczętowana, pochodzi z 24 słów, a żadne urządzenie nie ma jego prywatnej połowy. Dlatego kopię można bezpiecznie trzymać na wspólnym dysku albo pendrivie.

Domyślnie kopie trafiają do folderu `backups` w folderze danych Hush, skąd zabierają je Time Machine i podobne narzędzia. Żeby trzymać kopie poza komputerem, wskaż folder, który kopiuje usługa synchronizacji, albo dysk zewnętrzny:

```sh
hush backup-dir ~/Dropbox/Hush       # albo: hush backup-dir off
hush backup                          # jedna teraz
hush restore-backup "Hush backup 2026-12-05 1430.hushbackup"   # pyta o 24 słowa
```

`hush restore-backup` działa też na urządzeniu, które nie jest jeszcze skonfigurowane: najpierw odtwarza tożsamość z frazy.

Aplikacje robią to samo w Ustawieniach, w części **Kopie zapasowe**: ostatnia kopia, **Utwórz kopię teraz** i **Przywróć z kopii…**, które prosi o plik kopii, a potem o 24 słowa. Brakujące hasła wracają; te, które nadal masz albo które zostały później usunięte, zostają bez zmian. Na telefonie codzienne kopie zostają w pamięci aplikacji, którą obejmuje kopia zapasowa telefonu; **Zapisz kopię** umieszcza kopię gdzie indziej.

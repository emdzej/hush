# Tożsamość i urządzenia

**Tożsamość** powstaje na pierwszym urządzeniu. To klucz główny wyprowadzony z 24-wyrazowego **klucza odzyskiwania**. Pokazuje się go przy tworzeniu tożsamości, a później można go ponownie wyświetlić lub wyeksportować na każdym z twoich urządzeń (`hush recovery-phrase` albo Ustawienia w aplikacjach). Każde urządzenie ma własny klucz i certyfikat podpisany przez tożsamość.

## Dodawanie urządzenia

1. Nowe urządzenie prosi o dołączenie i pokazuje krótki kod.
2. Dowolne zaufane urządzenie pokazuje ten sam kod i prosi o zatwierdzenie.
3. Zatwierdzenie zawsze wymaga ponownego uwierzytelnienia.

Pierwsze urządzenie nie musi być potem włączone. W jednej sieci może współistnieć wiele tożsamości; nigdy nie widzą swoich danych.

## Usuwanie urządzenia

`hush remove <urządzenie>` sprawia, że pozostałe urządzenia przestają mu ufać, i rozpoczyna nowy klucz sejfu, którego usunięte urządzenie nie otrzyma. Urządzenia, które były offline, nadrobią zmiany przy następnym połączeniu. Usunięte urządzenie zachowuje to, co zdążyło zsynchronizować, a jeśli jest w tej chwili osiągalne, dowie się o usunięciu.

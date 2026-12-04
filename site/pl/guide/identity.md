# Tożsamość i urządzenia

**Tożsamość** powstaje na pierwszym urządzeniu. To klucz główny wyprowadzony z 24-wyrazowego **klucza odzyskiwania**, pokazywanego tylko raz. Każde urządzenie ma własny klucz i certyfikat podpisany przez tożsamość.

## Dodawanie urządzenia

1. Nowe urządzenie prosi o dołączenie i pokazuje krótki kod.
2. Dowolne zaufane urządzenie pokazuje ten sam kod i prosi o zatwierdzenie.
3. Zatwierdzenie zawsze wymaga ponownego uwierzytelnienia.

Pierwsze urządzenie nie musi być potem włączone. W jednej sieci może współistnieć wiele tożsamości; nigdy nie widzą swoich danych.

## Usuwanie urządzenia

Usunięcie urządzenia zmienia klucz sejfu dla pozostałych. Usunięte urządzenie zachowuje to, co zdążyło zsynchronizować.

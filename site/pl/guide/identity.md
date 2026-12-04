# Tożsamość i urządzenia

**Tożsamość** powstaje na pierwszym urządzeniu. To klucz główny wyprowadzony z 24-wyrazowego **klucza odzyskiwania**, pokazywanego tylko raz. Każde urządzenie ma własny klucz i certyfikat podpisany przez tożsamość.

## Nazwa

Przy tworzeniu tożsamości nadajesz jej nazwę, zwykle własne imię. Urządzenia, które chcą dołączyć, pokazują pobliskie tożsamości pod tą nazwą, a pod spodem urządzenie, na którym ją znaleziono („Alex, przez MacBook Pro”), więc wiesz, do czego dołączasz. Nazwa jest podpisana przez tożsamość, więc inne urządzenie w sieci nie może jej podrobić.

Zmienisz ją w **Ustawienia → Tożsamość** na dowolnym urządzeniu albo poleceniem `hush rename "Nowa nazwa"`; pozostałe urządzenia przejmą ją przy następnym połączeniu. Każde urządzenie nosi nazwę komputera lub telefonu (nazwę systemową) i zmienia ją razem z nią.

## Dodawanie urządzenia

1. Nowe urządzenie prosi o dołączenie i pokazuje krótki kod.
2. Dowolne zaufane urządzenie pokazuje ten sam kod i prosi o zatwierdzenie.
3. Zatwierdzenie zawsze wymaga ponownego uwierzytelnienia.

Pierwsze urządzenie nie musi być potem włączone. W jednej sieci może współistnieć wiele tożsamości; nigdy nie widzą swoich danych.

## Usuwanie urządzenia

`hush remove <urządzenie>` sprawia, że pozostałe urządzenia przestają mu ufać, i rozpoczyna nowy klucz sejfu, którego usunięte urządzenie nie otrzyma. Urządzenia, które były offline, nadrobią zmiany przy następnym połączeniu. Usunięte urządzenie zachowuje to, co zdążyło zsynchronizować, a jeśli jest w tej chwili osiągalne, dowie się o usunięciu.

---
layout: home
hero:
  name: Hush
  text: Kopiuj tu. Wklej tam. Ani słowa.
  tagline: Menedżer schowka i menedżer haseł dla Twoich własnych urządzeń. Bez serwera, bez konta, bez chmury.
  actions:
    - theme: brand
      text: Jak to działa
      link: /pl/guide/
    - theme: alt
      text: Zobacz wycieczkę
      link: /pl/guide/tour
    - theme: alt
      text: GitHub
      link: https://github.com/emdzej/hush
features:
  - title: Schowek wszędzie
    details: "Skopiuj na jednym urządzeniu, wklej na drugim. Skrót wkleja ostatni element albo otwiera listę z ostatnich 24 godzin: tekst, obrazy i pliki."
  - title: Hasła na lata
    details: "Zaszyfrowany sejf replikowany między Twoimi urządzeniami, z wyborem danych logowania pod skrótem. Import z aplikacji Hasła Apple."
  - title: Zero infrastruktury
    details: "Urządzenia znajdują się w sieci lokalnej lub tailnecie i synchronizują się z szyfrowaniem end-to-end. Nic nie trafia do chmury."
  - title: Twoje klucze, magazyn systemu
    details: "Klucze są w Pęku kluczy, Windows Hello, Secret Service albo Android Keystore. Jedyną kopią zapasową jest 24-wyrazowy klucz odzyskiwania."
---

## Zobacz

<div class="shots">
<figure>
<img src="/screens/mac-clips.png" alt="Okno wyboru ze schowka Hush w macOS" />
<figcaption>Ostatnie kopie ze wszystkich urządzeń, tam gdzie piszesz.</figcaption>
</figure>
<figure>
<img src="/screens/mac-passwords.png" alt="Okno wyboru danych logowania Hush w macOS" />
<figcaption>Dane logowania pozostają ukryte i są wpisywane w pole, nigdy kopiowane.</figcaption>
</figure>
</div>

## Jak podróżuje skopiowany element

<div class="hush-steps">
<div><span class="n">1</span><b>Kopiujesz</b>Naciskasz kopiuj jak zwykle. Hush zapisuje to i informuje pozostałe urządzenia, że jest nowy element. Nic więcej.</div>
<div><span class="n">2</span><b>Wybierasz</b>Skrót otwiera małe okno dokładnie tam, gdzie piszesz, z ostatnimi elementami ze wszystkich urządzeń.</div>
<div><span class="n">3</span><b>Wklejasz</b>Dopiero teraz treść jest przesyłana, prosto z urządzenia, które ją ma, zaszyfrowana i sprawdzona względem sumy kontrolnej.</div>
</div>

## Wszędzie, gdzie pracujesz

<div class="hush-pills"><span>macOS</span><span>Windows</span><span>Linux</span><span>iOS i iPadOS</span><span>Android</span><span>Sieć lokalna</span><span>Tailscale</span></div>

## Prywatność z założenia

Twoje urządzenia tworzą małą sieć, do której dołączysz tylko Ty: nowe urządzenie musi zatwierdzić jedno z już zaufanych. Nie ma serwera do włamania, konta do wyłudzenia ani telemetrii. Jeśli stracisz wszystkie urządzenia, wrócisz dzięki 24-wyrazowemu kluczowi odzyskiwania, a nikt inny tego nie zrobi.

::: tip Wczesna faza prac
Silnik i wiersz poleceń już działają. Aplikacje natywne i skróty są następne. Śledź postępy na [GitHubie](https://github.com/emdzej/hush).
:::

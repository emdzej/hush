---
layout: home
hero:
  name: Hush
  text: Kopiuj tu. Wklej tam. Ani słowa.
  tagline: Twoje hasła i schowek na każdym Twoim urządzeniu, bez niczyjej chmury po drodze. Bez konta, bez abonamentu.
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
    details: "Zaszyfrowany sejf replikowany między Twoimi urządzeniami, z kodami jednorazowymi, sieciami Wi-Fi i wyborem danych logowania pod skrótem. Import z aplikacji Hasła Apple."
  - title: Zero infrastruktury
    details: "Urządzenia znajdują się w sieci lokalnej, w tailnecie albo przez Bluetooth i synchronizują się z szyfrowaniem end-to-end. Nic nie trafia do chmury."
  - title: Twoje klucze, magazyn systemu
    details: "Klucze są w Pęku kluczy, Secret Service albo Android Keystore (na Windowsie na razie w pliku, który czytasz tylko Ty). Jedyną kopią zapasową jest 24-wyrazowy klucz odzyskiwania."
---

## Twoje sekrety zostają u Ciebie

Nie potrzebujesz usługi w chmurze, żeby mieć hasła i schowek na wszystkich swoich urządzeniach. Urządzenia poradzą sobie same. Tworzą sieć Hush, małą prywatną sieć, do której dołączysz tylko Ty, i synchronizują się bezpośrednio ze sobą. Dane należą do Ciebie i żadna firma ich nie widzi, bo nie ma firmowego serwera, na który mogłyby trafić.

A laptop w biurze albo telefon na danych komórkowych? Dodaj je do prywatnej sieci, takiej jak [Tailscale](https://tailscale.com), a zostaną w sieci Hush, gdziekolwiek są.

I nie ma abonamentu. Żadnych miesięcznych opłat, żadnej wersji premium. Hush jest darmowy i otwarty, na licencji GPL v3. Aplikacja na iPhone'a i iPada kosztuje w [App Store](https://apps.apple.com/app/id6845405760) jednorazowo 4,99 USD (w Polsce około 25 zł), a ten sam zakup obejmie wersję na Maca, gdy się pojawi; cena pokrywa opłatę deweloperską Apple. Na pozostałe systemy pobierzesz ją za darmo. Aplikacja na Androida już wkrótce trafi do Google Play.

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

<div class="hush-pills"><span>macOS</span><span>Windows</span><span>Linux</span><span>iOS i iPadOS</span><span>Android</span><span>Sieć lokalna</span><span>Tailscale</span><span>Bluetooth</span></div>

<div class="hush-get"><a class="hush-badge" href="https://apps.apple.com/app/id6845405760"><img class="only-light" src="/badges/app-store-black-pl.svg" alt="Pobierz w App Store" /><img class="only-dark" src="/badges/app-store-white-pl.svg" alt="Pobierz w App Store" /></a><p class="hush-soon">Na iPhone'a i iPada; wersja na Maca już wkrótce. Na Androida już wkrótce w <strong>Google Play</strong>.</p></div>

## Prywatność z założenia

Twoje urządzenia tworzą małą sieć, do której dołączysz tylko Ty: nowe urządzenie musi zatwierdzić jedno z już zaufanych. Nie ma serwera do włamania, konta do wyłudzenia ani telemetrii. Jeśli stracisz wszystkie urządzenia, wrócisz dzięki 24-wyrazowemu kluczowi odzyskiwania, a nikt inny tego nie zrobi.

::: tip Wczesna faza
Hush działa na macOS, Windows, Linuksie, iOS i Androidzie, ale jest młody: spodziewaj się niedoróbek. Hush na iPhone'a i iPada jest w [App Store](https://apps.apple.com/app/id6845405760); wersje na Maca i z Google Play już wkrótce. Śledź postępy na [GitHubie](https://github.com/emdzej/hush).
:::

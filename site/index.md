---
layout: home
hero:
  name: Hush
  text: Copy here. Paste there. Tell no one.
  tagline: Your passwords and clipboard on every device you own, without anyone's cloud in the middle. No account, no subscription.
  actions:
    - theme: brand
      text: How it works
      link: /guide/
    - theme: alt
      text: Take the tour
      link: /guide/tour
    - theme: alt
      text: GitHub
      link: https://github.com/emdzej/hush
features:
  - title: Clipboard, everywhere
    details: "Copy on one device, paste on another. A hotkey pastes the latest item or opens a picker of the last 24 hours: text, images and files."
  - title: Passwords, long term
    details: "An encrypted vault replicated across your devices, with one-time codes, Wi-Fi networks and a credentials picker on a hotkey. Import from Apple Passwords."
  - title: No infrastructure
    details: "Devices find each other on your LAN, your tailnet or over Bluetooth, and sync end-to-end encrypted. Nothing is uploaded anywhere."
  - title: Your keys, your OS store
    details: "Keys live in Keychain, the Secret Service or the Android Keystore (Windows: a file only you can read, for now). A 24-word recovery key is the only backup."
---

## Your secrets stay with you

You don't need a cloud service to have your passwords and your clipboard on all your devices. Your devices can do that themselves. They form the Hush mesh, a small private network that only you can join, and sync with each other directly. You own the data, and no company ever sees it, because there is no company server for it to go to.

What about the laptop at the office, or the phone on mobile data? Put them on a private network such as [Tailscale](https://tailscale.com) and they stay in the mesh, wherever they are.

And there is no subscription. No monthly cost, no premium tier. Hush is free and open source under the GPL v3. The app for iPhone and iPad costs a one-time $4.99 on the [App Store](https://apps.apple.com/app/id6845405760), and the same purchase will cover the Mac version when it arrives; the price covers Apple's developer fee. On every other system it's a free download. The Android app is coming soon to Google Play.

## See it

<div class="shots">
<figure>
<img src="/screens/mac-clips.png" alt="The Hush clips picker on macOS" />
<figcaption>Recent copies from every device, at the spot where you are typing.</figcaption>
</figure>
<figure>
<img src="/screens/mac-passwords.png" alt="The Hush credentials picker on macOS" />
<figcaption>Logins stay masked and are typed into the field, never copied.</figcaption>
</figure>
</div>

## How a copy travels

<div class="hush-steps">
<div><span class="n">1</span><b>Copy</b>Press copy as usual. Hush notes it and tells your other devices a clip exists, nothing more.</div>
<div><span class="n">2</span><b>Pick</b>Hit the hotkey. A small picker opens right where you are typing, with your recent clips from every device.</div>
<div><span class="n">3</span><b>Paste</b>Only now does the content move, straight from the device that has it, encrypted and checked against its hash.</div>
</div>

## Everywhere you work

<div class="hush-pills"><span>macOS</span><span>Windows</span><span>Linux</span><span>iOS and iPadOS</span><span>Android</span><span>LAN</span><span>Tailscale</span><span>Bluetooth</span></div>

<div class="hush-get"><a class="hush-badge" href="https://apps.apple.com/app/id6845405760"><img class="only-light" src="/badges/app-store-black-en.svg" alt="Download on the App Store" /><img class="only-dark" src="/badges/app-store-white-en.svg" alt="Download on the App Store" /></a><p class="hush-soon">For iPhone and iPad; Mac coming soon. Android coming soon to <strong>Google Play</strong>.</p></div>

## Private by construction

Your devices form a small network that only you can join: a new device must be approved by one you already trust. There is no server to breach, no account to phish and no telemetry. If you lose every device, the 24-word recovery key is how you get back in, and nobody else can.

::: tip Early days
Hush runs on macOS, Windows, Linux, iOS and Android, but it is young: expect rough edges. Hush for iPhone and iPad is on the [App Store](https://apps.apple.com/app/id6845405760); the Mac and Google Play versions are coming soon. Follow along on [GitHub](https://github.com/emdzej/hush).
:::

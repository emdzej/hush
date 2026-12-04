---
layout: home
hero:
  name: Hush
  text: Copy here. Paste there. Tell no one.
  tagline: A clipboard manager and a password manager for your own devices. No server, no account, no cloud.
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
    details: "An encrypted vault replicated across your devices, with a credentials picker on a hotkey. Import from Apple Passwords."
  - title: No infrastructure
    details: "Devices find each other on your LAN or tailnet and sync end-to-end encrypted. Nothing is uploaded anywhere."
  - title: Your keys, your OS store
    details: "Keys live in Keychain, Windows Hello, Secret Service or Android Keystore. A 24-word recovery key is the only backup."
---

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

<div class="hush-pills"><span>macOS</span><span>Windows</span><span>Linux</span><span>iOS and iPadOS</span><span>Android</span><span>LAN</span><span>Tailscale</span></div>

## Private by construction

Your devices form a small network that only you can join: a new device must be approved by one you already trust. There is no server to breach, no account to phish and no telemetry. If you lose every device, the 24-word recovery key is how you get back in, and nobody else can.

::: tip Early development
The engine and command line work today. The native apps and hotkeys come next. Follow along on [GitHub](https://github.com/emdzej/hush).
:::

# How it works

Hush has two equal halves on one engine: a **clipboard manager** and a **password manager** (logins, one-time codes and Wi-Fi networks). Both are replicated between the devices that belong to your **identity**.

- Devices find each other on the local network (mDNS), over a tailnet such as Tailscale, or by a typed address.
- With no shared network at all, a phone and a computer can still sync over **Bluetooth LE** (see [Without a network](#without-a-network)).
- Every connection is mutually authenticated and end-to-end encrypted.
- Nothing leaves your devices, and there is no telemetry.

**Platforms:** macOS, Windows, Linux, iOS/iPadOS and Android.

## Without a network

Sometimes your devices share no network: on a train, or when you want to give your phone the Wi-Fi password before it can join that Wi-Fi. Then the phone and the computer talk over Bluetooth LE instead. The connection on top is the same as on Wi-Fi: the same device keys, the same encryption, the same sync. Bluetooth only carries the bytes.

- The phone (iPhone, or Android with Bluetooth turned on in Settings) waits for a connection; the computer (macOS, Windows, Linux) looks for it.
- Only your own devices connect to each other: the phone hands out a short token that changes every 15 minutes and that only devices of your identity can recognise.
- When a normal network appears, Hush moves the connection to it.
- On iPhone this works while Hush is open.

Two phones, or two computers, cannot pair up this way yet. Bluetooth sync has been tested end to end over a simulated link, not yet between real radios.

::: tip Early days
All five apps work and sync with each other, but Hush is young. Each platform's page in [Apps](/guide/apps) says what has been tested and what has not. Start with [Getting started](/guide/getting-started).
:::

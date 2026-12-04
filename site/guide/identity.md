# Identity and devices

An **identity** is created on your first device. It is a root key derived from a 24-word **recovery key**, shown once. Every device has its own key and a certificate signed by the identity.

## Naming it

You give the identity a name when you create it, usually your own name. Devices that want to join list nearby identities by that name, with the device it was found on underneath ("Alex, via MacBook Pro"), so you know what you are joining. The name is signed by the identity, so it cannot be forged by another device on the network.

Rename it in **Settings → Identity** on any of your devices, or with `hush rename "New name"`; the others pick it up when they next connect. Each device is named after the computer or phone itself (its system name), and follows when you rename that.

## Adding a device

1. The new device asks to join and shows a short code.
2. Any device you already trust shows the same code and asks you to approve.
3. Approval always asks you to authenticate again.

The first device does not need to be online afterwards. Several identities can share a network; they never see each other's data.

## Removing a device

`hush remove <device>` makes your other devices stop trusting it and starts a new vault key that the removed device never receives. Devices that were offline catch up the next time they connect. The removed device keeps whatever it had already synced, and it is told it was removed if it is reachable at that moment.

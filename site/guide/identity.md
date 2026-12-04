# Identity and devices

An **identity** is created on your first device. It is a root key derived from a 24-word **recovery key**, shown once. Every device has its own key and a certificate signed by the identity.

## Adding a device

1. The new device asks to join and shows a short code.
2. Any device you already trust shows the same code and asks you to approve.
3. Approval always asks you to authenticate again.

The first device does not need to be online afterwards. Several identities can share a network; they never see each other's data.

## Removing a device

Removing a device rotates the vault key for the rest. The removed device keeps whatever it had already synced.

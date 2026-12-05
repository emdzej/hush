# Identity and devices

An **identity** is created on your first device. It is a root key derived from a 24-word **recovery key**, shown once. The root key signs the first device's certificate and is then dropped: no device stores it. Every later device gets its certificate from the device that approved it, so your devices vouch for each other.

## Naming it

You give the identity a name when you create it, usually your own name. Devices that want to join list nearby identities by that name, with the device it was found on underneath ("Alex, via MacBook Pro"), so you know what you are joining. The name is signed by one of your devices, so a device outside your identity cannot forge it.

Rename it in **Settings → Identity** on any of your devices, or with `hush rename "New name"`; the others pick it up when they next connect. Each device is named after the computer or phone itself (its system name), and follows when you rename that.

## Adding a device

1. The new device asks to join and shows a short code.
2. Any device you already trust shows the same code and asks you to approve.
3. Approval always asks you to authenticate again.
4. The new device asks you to confirm the code there too. It joins only after that, so a device pretending to be yours cannot pull it into a network of its own.

The first device does not need to be online afterwards. Several identities can share a network; they never see each other's data.

The new device gets its own copy of each vault key, sealed to a key only it holds. Nothing that is sent while joining is enough to act as the identity.

## Removing a device

**Remove** on the Devices page (or `hush remove <device>`) asks first, then makes your other devices stop trusting it and starts a new vault key that the removed device never receives. Devices that were offline catch up the next time they connect. From then on the removed device cannot approve, remove or write anything your devices accept.

When the removed device next comes online, it erases its passwords and clips. A device in someone else's hands may never come online, so after losing one also change the passwords that mattered.

If two devices remove each other (say, a stolen laptop removes the phone that removed it), both are out until you settle it with the recovery phrase. Every app says when this has happened: remove the device you no longer trust there and type the 24 words when asked, or run `hush remove <device> --with-phrase`. The other device comes back.

## Rebuilding a device from the recovery phrase

`hush restore` on a fresh device rebuilds the identity from the 24 words. When it reaches one of your other devices, they recognise it, let it back in and seal it the vault keys, so it gets everything without an approval. If no other device is left, bring the passwords back from a [backup](#backups).

## Backups

Hush writes a backup of your passwords every day on every device, computers and phones, and keeps the last seven. Every device can write one, but only the recovery phrase opens it: the key it is sealed to comes from the 24 words, and no device holds the private half. So a backup is safe to keep on a shared drive or a USB stick.

By default backups go to the `backups` folder in Hush's data folder, where Time Machine and similar tools pick them up. To keep copies off the computer, point them at a folder a sync service copies, or at an external drive:

```sh
hush backup-dir ~/Dropbox/Hush       # or: hush backup-dir off
hush backup                          # one now
hush restore-backup "Hush backup 2026-12-05 1430.hushbackup"   # asks for the 24 words
```

`hush restore-backup` also works on a device that is not set up yet: it rebuilds the identity from the phrase first.

The apps do the same in Settings, under **Backups**: the last backup, **Back Up Now**, and **Restore from Backup…**, which asks for a backup file and then the 24 words. Passwords that are missing come back; those you still have, or deleted since, are left as they are. On a phone the daily backups stay in the app's own storage, which the phone's own backup includes; **Save a backup** puts a copy somewhere else.

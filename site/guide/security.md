# Security

- **Keys** live in the OS secure store (Keychain on Apple devices, the Secret Service on Linux, the Android Keystore), non-exportable where hardware allows. On Windows keys are encrypted with DPAPI under your Windows account, so the files are useless to another account or on another PC; keys written by older versions are protected the first time they are read.
- **Data at rest** is a SQLCipher database; its key is released by the OS store.
- **Records are signed** by the writing device. Unpaired or removed devices cannot inject data.
- **No device holds the identity key.** It is derived from the 24 words when you create or restore the identity, and dropped. Devices vouch for the devices they approve; a removed device can no longer approve, remove or write.
- **Removal** starts a new vault key, sealed to each remaining device's own key. A removed device that comes back online erases its passwords and clips.
- **Backups** are sealed to a key derived from the 24 words: every device can write one, only the words open it.
- **Lock.** On a Mac, the engine locks after 5 minutes without use. Then showing a password or a one-time code, exporting, deleting a password, approving a device and removing one all ask for Touch ID or your login password first. The engine asks for it itself, so another program on your Mac cannot skip it: it can only make the prompt appear. `hush lock`, or **Lock Passwords** in the menu, locks at once. The Android app asks for your screen lock before it shows or copies a password. The other apps do not ask yet.
- **Recovery** is a 24-word key. There is no server-side recovery.
- **Bluetooth** carries the same encrypted, authenticated connection as Wi-Fi. Anyone nearby can see that a Hush device is there, but not whose it is: the token it hands out is derived from your identity's key and changes every 15 minutes, and only your devices can check it.

## Limits

A stolen unlocked device, or a compromised operating system, defeats the model. Hush reduces exposure; it cannot remove it.

A removed device that stays offline keeps what it had already synced: change the passwords that mattered. A stolen device can also remove the device that removed it, if it reaches a device that has not heard of its own removal yet. Both are then out, and the recovery phrase settles it (`hush remove <device> --with-phrase`). That is a denial of service; it never gives the stolen device access.

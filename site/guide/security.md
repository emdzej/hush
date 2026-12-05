# Security

- **Keys** live in the OS secure store (Keychain on Apple devices, the Secret Service on Linux, the Android Keystore), non-exportable where hardware allows. On Windows keys are encrypted with DPAPI under your Windows account, so the files are useless to another account or on another PC; keys written by older versions are protected the first time they are read.
- **Data at rest** is a SQLCipher database; its key is released by the OS store.
- **Records are signed** by the writing device. Unpaired or removed devices cannot inject data.
- **No device holds the identity key.** It is derived from the 24 words when you create or restore the identity, and dropped. Devices vouch for the devices they approve; a removed device can no longer approve, remove or write.
- **Removal** starts a new vault key, sealed to each remaining device's own key. A removed device that comes back online erases its passwords and clips.
- **Backups** are sealed to a key derived from the 24 words: every device can write one, only the words open it.
- **Lock.** On a computer, the engine locks after 5 minutes without use. Then showing a password or a one-time code, typing one, exporting, deleting a password, approving a device and removing one all ask for you first: Touch ID or your login password on a Mac, Windows Hello on Windows, your own password through polkit on Linux. The engine asks for it itself, so another program cannot skip it: it can only make the prompt appear. `hush lock`, or **Lock Passwords** in the Mac menu, locks at once. On Linux the lock needs its polkit policy, installed with `install.sh --lock`; without it the engine warns and stays unlocked.
- **Phones** ask for Face ID, the passcode or your screen lock before a password is shown or copied, and before export, approve and remove; on iPhone one answer lasts 5 minutes while Hush stays on screen. Android says so when the phone has no screen lock, because then there is nothing to ask.
- **Asks first.** Approving a join names the device and its code and asks again; the button never moves under the pointer. Removing a device and deleting a password ask first.
- **Typing a password.** The pickers type only into the window they opened over: if another window comes to the front, they stop. A login matched only by the window title needs a second press, and a bare digit picks clips, never passwords.
- **On screen.** While a password, a one-time code, a Wi-Fi QR code or the recovery words are shown, the window is kept out of screenshots and screen recording. A Wi-Fi QR code appears only when you ask for it.
- **Clipboard.** Passwords Hush copies are marked so clipboard managers and cloud clipboards skip them, and cleared after 30 seconds.
- **Recovery** is a 24-word key. There is no server-side recovery.
- **Bluetooth** carries the same encrypted, authenticated connection as Wi-Fi. Anyone nearby can see that a Hush device is there, but not whose it is: the token it hands out is derived from your identity's key and changes every 15 minutes, and only your devices can check it.

## Limits

A stolen unlocked device, or a compromised operating system, defeats the model. Hush reduces exposure; it cannot remove it.

A removed device that stays offline keeps what it had already synced: change the passwords that mattered. A stolen device can also remove the device that removed it, if it reaches a device that has not heard of its own removal yet. Both are then out, and the recovery phrase settles it: remove the device you no longer trust in any app and type the words, or run `hush remove <device> --with-phrase`. That is a denial of service; it never gives the stolen device access.

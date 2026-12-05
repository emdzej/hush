# Security

- **Keys** live in the OS secure store (Keychain on Apple devices, the Secret Service on Linux, the Android Keystore), non-exportable where hardware allows. Windows has no native store yet: keys are in a file only your user can read, until the DPAPI store is done.
- **Data at rest** is a SQLCipher database; its key is released by the OS store.
- **Records are signed** by the writing device. Unpaired or removed devices cannot inject data.
- **Unlock** per use, after an idle timeout (5 minutes by default on desktop), or until further notice (opt-in per device).
- **Recovery** is a 24-word key. There is no server-side recovery.
- **Bluetooth** carries the same encrypted, authenticated connection as Wi-Fi. Anyone nearby can see that a Hush device is there, but not whose it is: the token it hands out is derived from your identity's key and changes every 15 minutes, and only your devices can check it.

## Limits

A stolen unlocked device, or a compromised operating system, defeats the model. Hush reduces exposure; it cannot remove it.

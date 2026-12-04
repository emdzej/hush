# Security

- **Keys** live in the OS secure store (Keychain, Windows Hello/DPAPI, Secret Service, Android Keystore), non-exportable where hardware allows.
- **Data at rest** is a SQLCipher database; its key is released by the OS store.
- **Records are signed** by the writing device. Unpaired or removed devices cannot inject data.
- **Unlock** per use, after an idle timeout (5 minutes by default on desktop), or until further notice (opt-in per device).
- **Recovery** is a 24-word key. There is no server-side recovery.

## Limits

A stolen unlocked device, or a compromised operating system, defeats the model. Hush reduces exposure; it cannot remove it.

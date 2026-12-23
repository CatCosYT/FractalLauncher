# Privacy Policy — Fractal Launcher

Last updated: December 2026 · Applies to all releases of Fractal Launcher ("the launcher").

## 1. Short version
Fractal Launcher has **no backend server, no telemetry, no analytics and no advertising**.
Nothing about you is collected, logged or transmitted to the launcher developers.
All data the launcher works with stays on your device or is sent directly to the
third-party services you explicitly use (Mojang/Microsoft, CurseForge, Modrinth, Ely.by, Adoptium).

## 2. Data stored locally
| Data | Where | Purpose |
| --- | --- | --- |
| Settings, storage paths | OS config dir (`%APPDATA%\fractal-launcher\…` on Windows) | Launcher preferences |
| Account metadata (username, UUID, timestamps, labels) | `accounts.json` in the same dir | Account switching |
| Profiles, mods, packs, worlds | Your chosen instances/data dirs | Game management |
| Download cache, skin cache | Data dir (`downloads/`, `skins-cache/`) | Faster reinstalls |
| Game logs | In memory only (rolling window), never written to disk by the launcher | Launch console |
| Installer log | `%TEMP%\FractalLauncher-Setup.log` | Setup troubleshooting |

## 3. Credentials
- Microsoft sign-in uses OAuth 2.0 + PKCE in **your system browser**; the launcher never sees your password.
- Refresh/access tokens (Microsoft, Ely.by) are stored **only in the operating-system credential vault**
  (Windows Credential Manager / macOS Keychain / Linux Secret Service, service name `FractalLauncher`).
- Ely.by passwords are sent once over TLS directly to `authserver.ely.by` and are not stored.
- Removing an account or signing out deletes its vault entry immediately.

## 4. Network endpoints the launcher contacts
All requests are user-initiated (catalog search, installs, sign-in, skin lookups, update checks).
- `piston-meta.mojang.com`, `resources.download.minecraft.net`, `libraries.minecraft.net` — official game files, Java runtimes.
- `api.mojang.com`, `sessionserver.mojang.com` — username→UUID and skin/cape lookups.
- `login.microsoftonline.com`, `*.xboxlive.com`, `api.minecraftservices.com` — Microsoft authentication, ownership check, skins.
- `api.curseforge.com`, `api.modrinth.com` — catalog search and mod downloads.
- `authserver.ely.by`, `skinsystem.ely.by`, `account.ely.by` — optional Ely.by accounts and skins.
- `api.adoptium.net`, Fabric/Forge/NeoForge maven repositories — loaders and Java.
- `api.github.com` — release metadata for the optional self-update check.
Sent data is limited to what each API requires (search query, auth codes, standard headers including
User-Agent `FractalLauncher/<version>`). No launcher-side identifiers, statistics or fingerprints are added.

## 5. Local-only network services
The launcher binds two loopback listeners on `127.0.0.1` (OAuth callback on port 17237 and an
authlib-injector texture proxy on an ephemeral port). They are not reachable from other machines
and exist only to complete sign-in and skin rendering.

## 6. Discord Rich Presence (optional)
If Discord is running and a Discord client ID is configured, activity text (profile name, loader,
optionally the server address you play on) is passed to the **local Discord client** via IPC.
Disable it by not configuring a Discord client ID / closing Discord.

## 7. Children
The launcher is not directed at children under 13 and knowingly collects no data from anyone,
of any age.

## 8. Your control and deletion
- Settings → Storage → clear cache; Settings → Accounts → remove account (deletes tokens).
- Uninstalling removes the program; deleting the launcher data directory removes everything else.
- Language packs, profiles and logs are plain files you can inspect or delete at any time.

## 9. Changes & contact
Material changes to this policy are announced in release notes.
Questions: open an issue in the project repository or contact the maintainer (see repository profile).
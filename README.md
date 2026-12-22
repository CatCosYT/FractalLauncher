# Fractal Launcher

An open-source, cross-platform desktop launcher and modpack manager for **Minecraft: Java Edition**, built with **Tauri v2**, **React**, **TypeScript**, and **Rust**.

> **NOT AN OFFICIAL MINECRAFT PRODUCT. NOT APPROVED BY OR ASSOCIATED WITH MOJANG OR MICROSOFT.**

---

## Overview & Purpose of API Access

Fractal Launcher is a free, non-commercial desktop client developed by **Fractal Interactive** to help players manage isolated Minecraft instances, Java runtimes, mod loaders, and modpacks from CurseForge and Modrinth.

Access to the **Xbox Live** and **Minecraft Services APIs** (`https://minecraftservices.com`) is requested strictly for the following user-initiated features:
1. **Official Sign-In:** Authenticate users with their personal Microsoft accounts using OAuth 2.0 Authorization Code Flow with PKCE.
2. **Ownership Verification:** Verify legitimate ownership of **Minecraft: Java Edition** via `GET /entitlements/mcstore`.
3. **Profile & Skin Retrieval:** Fetch the authenticated player's official UUID, username, and active skin/cape textures via `GET /minecraft/profile`.
4. **Skin Management:** Upload or reset official player skins (`POST /minecraft/profile/skins`, `DELETE /minecraft/profile/skins/active`) only when explicitly triggered by the user in the Skin Studio.

---

## Authentication & Account Modes

Fractal Launcher supports three clearly separated profile types without bypassing official Mojang session verification:

1. **Microsoft Account (Official):**
   - Uses Microsoft OAuth 2.0 + PKCE (`S256`) via the user's system browser (`https://live.com`) with an ephemeral local loopback callback (`http://127.0.0.1:<port>/auth/callback`).
   - Exchanges tokens through Xbox Live (`https://xboxlive.com` -> `https://xboxlive.com`) and `https://minecraftservices.com`, verifying `product_minecraft` / `game_minecraft` entitlements.
   - Required to connect to official `online-mode=true` Minecraft servers.
2. **Ely.by Skin & Custom Server Integration (Optional):**
   - Integrates with [Ely.by](https://ely.by) via standard `authlib-injector` client metadata redirection.
   - **Does not bypass official Mojang authentication or grant access to official `online-mode=true` servers.** It only enables custom skin rendering in singleplayer and multiplayer on community servers where the server administrator has explicitly installed the Ely.by server plugin/patch.
3. **Local Offline Profile:**
   - Intended strictly for local singleplayer testing and LAN worlds (`online-mode=false`), using standard v3 offline UUIDs with no session token.

### Credential Security
- All OAuth refresh tokens and session credentials are encrypted and stored locally in the operating system's native keyring (**Windows Credential Manager**, **macOS Keychain**, or **Linux Secret Service**).
- No client secrets are embedded in the binary or committed to source control.
- Fractal Launcher has no backend server and never collects, logs, or transmits user credentials or telemetry.

---

## Minecraft EULA & Asset Policy

- **No Redistributed Game Files:** This repository and its release builds do **not** contain, host, or distribute any Mojang/Microsoft binaries, `client.jar` files, assets, or libraries.
- **Official Endpoints Only:** Vanilla version manifests, client JARs, libraries, and game assets are downloaded directly from official Mojang servers (`https://mojang.com`, `libraries.minecraft.net`, `resources.download.minecraft.net`) onto the user's computer.
- **EULA Acceptance:** Users are presented with an explicit notice covering the [Minecraft EULA](https://minecraft.net), [Minecraft Usage Guidelines](https://minecraft.net), and [Microsoft Services Agreement](https://microsoft.com) prior to signing in or launching the game.

---

## Features

- **Multi-Account Switcher:** Instant switching between saved Microsoft, Ely.by, and local offline profiles.
- **Unified Mod & Modpack Browser:** Search and install modpacks, mods, resource packs, and shaders from **CurseForge** and **Modrinth**.
- **Modpack Archive Import:** Import CurseForge (`.zip`) and Modrinth (`.mrpack`) modpacks directly.
- **Runtime & Loader Automation:** Automatic installation and custom executable selection for **Java 8 / 17 / 21 / 25** and **Vanilla, Fabric, Forge, NeoForge**.
- **Isolated Instances:** Dedicated game directories, per-profile RAM/JVM flags, mod toggles, and automatic mod update checks.
- **3D Skin Studio:** Interactive 3D skin preview and pose viewer built with Three.js.
- **Discord Rich Presence:** Optional status integration displaying active modpack, loader, and singleplayer/multiplayer state.

---

## Configuration

Copy `.env.example` to `.env` and populate your keys before building or running:

```bash
cp .env.example .env
```

| Variable | Required | Description |
| :--- | :---: | :--- |
| `MSA_CLIENT_ID` | Yes | Microsoft Entra ID Application (Client) ID approved via [aka.ms/mce-reviewappid](https://aka.ms) |
| `CURSEFORGE_API_KEY` | Yes | API key from [CurseForge Console](https://curseforge.com) |
| `DISCORD_CLIENT_ID` | No | Optional Discord Application ID for Rich Presence |

---

## Development & Build

### Prerequisites
- **Node.js** (v20+) & **npm**
- **Rust** toolchain (`rustup` / `cargo`, stable)
- Platform dependencies for [Tauri v2](https://tauri.app)

### Run in Development Mode
```bash
npm install
npm run tauri dev
```

### Build Release Package
```bash
npm install
npm run tauri build
```

---

## Compliance & Legal

- See [EULA_COMPLIANCE.md](./EULA_COMPLIANCE.md) for Minecraft EULA, Microsoft Services Agreement, and API compliance details.
- **Minecraft** is a trademark of **Mojang Synergies AB**. Fractal Launcher is an independent open-source project and is not affiliated with, endorsed by, or sponsored by Mojang Studios or Microsoft Corporation.

## License

Released under the [MIT License](./LICENSE).

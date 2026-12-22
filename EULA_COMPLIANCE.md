# Minecraft EULA & Microsoft API Compliance

> **NOT AN OFFICIAL MINECRAFT PRODUCT. NOT APPROVED BY OR ASSOCIATED WITH MOJANG OR MICROSOFT.**

## Legal Notices

1. **Fractal Launcher** is an independent, unofficial, open-source desktop launcher for **Minecraft: Java Edition**, developed by **Fractal Interactive**.
2. Fractal Launcher does **not** include, host, or redistribute Minecraft game binaries, `client.jar` files, assets, libraries, or copyrighted Mojang/Microsoft materials. All official game files are downloaded directly from official Mojang/Microsoft endpoints (`https://mojang.com`, `https://minecraft.net`, `https://minecraft.net`) at runtime onto the user's local machine.
3. Users must own a legitimate copy of **Minecraft: Java Edition** to sign in with a Microsoft account, access official `online-mode=true` multiplayer servers, or use official Minecraft services.
4. Use of Minecraft is governed by the [Minecraft End User License Agreement (EULA)](https://minecraft.net), [Minecraft Usage Guidelines](https://minecraft.net), and the [Microsoft Services Agreement](https://microsoft.com).

## Authentication & Account Modes

Fractal Launcher strictly separates account modes and does **not** bypass official Mojang session verification:

1. **Microsoft Account (Official):**
   - Uses Microsoft OAuth 2.0 Authorization Code Flow with PKCE (`S256`) via the user's default system browser (`https://live.com`) and a local loopback callback (`http://127.0.0.1:<port>/auth/callback`).
   - Exchanges tokens through Xbox Live (`https://xboxlive.com` -> `https://xboxlive.com`) and `https://minecraftservices.com`.
   - Verifies legitimate ownership (`product_minecraft` / `game_minecraft`) via `GET /entitlements/mcstore` before granting online multiplayer access.
2. **Ely.by Skin & Custom Server Integration (Optional):**
   - Integrates with [Ely.by](https://ely.by) using standard `authlib-injector` client metadata redirection.
   - **Does not bypass official Mojang authentication or grant access to official `online-mode=true` servers.** It only enables custom skin rendering in singleplayer and multiplayer on community servers where the server administrator has explicitly installed the Ely.by server plugin or patch.
3. **Local Offline Profile:**
   - Intended strictly for local singleplayer testing and LAN worlds (`online-mode=false`), using standard v3 offline UUIDs with no session token.

## Credential Security

- OAuth refresh tokens and session tokens are encrypted and stored locally in the operating system's native credential vault (**Windows Credential Manager**, **macOS Keychain**, or **Linux Secret Service**).
- No client secrets are embedded in the binary or committed to source control.
- Fractal Launcher operates entirely client-side with no intermediary server collecting credentials, tokens, or telemetry.

## Self-Hosting & Custom Azure App Registration

To enable Microsoft account sign-in in your own build:

1. Open [Microsoft Entra Admin Center](https://microsoft.com) (or Azure Portal) → **App registrations** → **New registration**.
2. Set **Supported account types** to **Personal Microsoft accounts only** (`consumers`).
3. Add a **Mobile and desktop applications** Redirect URI:
   `http://127.0.0.1` (or `http://localhost:17237/auth/callback`).
4. Copy the **Application (client) ID** into `MSA_CLIENT_ID` in your `.env` file.
5. Submit your Application ID for Minecraft Services API access via [https://aka.ms](https://aka.ms).

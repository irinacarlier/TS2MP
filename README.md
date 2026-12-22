<p align="center">
  <img src="launcher/src/assets/logo.png" width="250" alt="TS2MP — The Sims 2 Multiplayer">
</p>

A fan-made multiplayer mod for **The Sims 2™ Legacy Collection** (Steam), and the launcher that finds servers, checks your game and starts it ready to play together.

> [!WARNING]
> **Early release.** Version 0.1.0 adds server passwords and bans. The dedicated server hands out its neighborhoods to the players, and the in-game mod downloads them while the game loads. What players do in the game is not kept yet.

## Download

Get the latest installer from the [Releases page](https://github.com/irinacarlier/TS2MP/releases) and run it. It installs for your Windows account only, no administrator rights needed, and adds a "The Sims 2™ Multiplayer" shortcut to the desktop and Start menu.

**Requirements:** Windows 10 or 11, The Sims 2™ Legacy Collection installed through Steam.

## What the launcher does

- **Finds servers** on your local network and on the internet, in one list: servers that chose to appear in the public list are marked with a globe. You can also join a server directly by its `IP:port`. It remembers the last addresses you used.
- **Asks for the password** of servers marked with a key, and can remember it for next time.
- **Checks compatibility** with each server: game version, mod version and the expansion packs the server accepts. If a server refuses some of your packs, they are turned off for that session only. Your game files are never changed.
- **Starts the game** with the right packs and hides itself while you play. It comes back when you quit the game.
- **Keeps the mod up to date** from this repository's releases. Every download is checked against its SHA-256 checksum before it is installed, and the mod is never replaced while the game is running.
- **Speaks** English, French, Spanish and German.

To be offered pre-release versions, start the launcher with `-prerelease`, for example by adding it at the end of a shortcut's target.

## What the in-game mod does

The launcher installs the mod in the game folder and keeps it up to date. It only acts when the game is started from the launcher to join a server; started from Steam, the game stays exactly as usual.

- **Downloads the server's neighborhood** while the game loads, into a separate copy. Only the files that changed since your last visit are downloaded, and each one is checked against its SHA-256 checksum.
- **Leaves your own game alone.** While you play online, the game reads and saves that copy, never your own neighborhoods.
- **Identifies your PC** to servers with a key it creates on first use (`%APPDATA%\TS2MP\identity.key`), so a server can ban a player whatever nickname they pick. Servers only ever see the public part of that key.
- **Explains a refusal.** If the server turns you down (different packs or mod version, wrong password, banned, removed by an administrator, connection lost), a message in the game's language says why, then the game closes.

## Host a server

The server runs on Windows or Linux and does not need the game installed.

1. Download the server archive for your system from the [Releases page](https://github.com/irinacarlier/TS2MP/releases) and extract it.
2. On a computer with the game, open each neighborhood you want to share once in single player, then quit. Copy the `Neighborhoods` folder from `Documents\EA Games\<your game>` next to the server program.
3. Run `ts2mp-server` (`./ts2mp-server` on Linux) once: it creates `server.cfg` and stops. In that file, set `game_version` to the version shown in the launcher's Settings, and `disabled_packs` to the numbers of the packs you turn off. `server.cfg.example` shows a filled-in file.
4. Open TCP port 7777 (the `port` setting) and UDP port 47777 in your firewall. For players outside your local network, also forward TCP port 7777 (the `port` setting) and UDP port 47777 on your router.
5. Run the server again. Type `list` to see the players, `kick <nickname> [text]` to disconnect one, `stop` to shut it down.

To appear in the public server list of every launcher, set `announce = true` in `server.cfg`. This makes your public IP address visible to everyone. The server only shows up if TCP port 7777 (the `port` setting) and UDP port 47777 are forwarded on your router; a host behind CGNAT (no public IPv4 address of its own) cannot be listed.

A neighborhood that needs a disabled pack is not sent. To change the neighborhoods, stop the server before replacing the `Neighborhoods` folder, then start it again.

Players need mod 0.1.0; the launcher installs it.

**Password.** Set `password` in `server.cfg` to ask for it from everyone who joins; leave it empty to keep the server open. It travels unencrypted, so never reuse a real password.

**Bans.** A ban follows the player's PC, whatever nickname they pick next. Type these in the server console:

- `ban <nickname> [reason]` bans a connected or recent player.
- `ban-ip <nickname> [reason]` also bans their IP address.
- `unban <nickname or fingerprint>` lifts a ban.
- `bans` shows the bans, with each fingerprint.

Bans are kept in `bans.json`, next to `server.cfg`. Only edit that file by hand while the server is stopped.

## Planned features

Where the mod is heading. Ticked items already work; the list may change with your feedback.

- [x] **Same game for everyone.** The launcher checks the game version, the mod version and the expansion packs before you join, so everyone plays with the same content.
- [ ] **One shared neighborhood.** Every player on a server plays in the same neighborhood, each with their own households, at the same time.
- [ ] **Lot ownership.** You claim a lot by playing it. Other players cannot enter or change it until you release it, even while you are offline. Apartment units are owned one by one.
- [x] **Your saves stay safe.** Online play uses its own copy of the neighborhood, sent by the server. Your offline game and saves are never touched.
- [x] **Dedicated server.** A separate program hosts the neighborhood. Find servers on your local network or join one by address.
- [x] **Public server list**, to find servers outside your local network.

Not planned for now: two players on the same lot at the same time.

## Adding a language

**Launcher**

1. Copy `launcher/src/i18n/en.json` to a new file named after the language code and translate the values.
2. Register it in `launcher/src/i18n/index.ts`.
3. Add the expansion pack names in that language in `launcher/src-tauri/src/packs.rs`.

**In-game mod**

1. Copy `dll/lang/en.txt` to a new file named after the language code and translate the text after each `=`.
2. Add it to `dll/src/resources.rc`, and map the game's language code to it in `dll/src/core/Lang.cpp`.
3. Add the code to the list in `dll/tests/LangTests.cpp`.

The tests check that every language has the same keys as English.

## Contributing

Ideas, bug reports and comments are welcome in [Issues](https://github.com/irinacarlier/TS2MP/issues).

## License

TS2MP is free software under the [GNU General Public License v3.0](LICENSE).

This is an unofficial fan project, not affiliated with or endorsed by Electronic Arts or Maxis. The Sims is a trademark of Electronic Arts Inc. You need your own copy of the game to play.

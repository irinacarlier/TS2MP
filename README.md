<p align="center">
  <img src="launcher/src/assets/logo.png" width="250" alt="TS2MP — The Sims 2 Multiplayer">
</p>

A fan-made multiplayer mod for **The Sims 2™ Legacy Collection** (Steam), and the launcher that finds servers, checks your game and starts it ready to play together.

> [!WARNING]
> **Early release.** Version 0.0.1 ships the launcher only. The in-game mod is being rewritten and is not released yet, so joining a server starts the game but does not connect it to anyone for now.

## Download

Get the latest installer from the [Releases page](https://github.com/irinacarlier/TS2MP/releases) and run it. It installs for your Windows account only, no administrator rights needed, and adds a "The Sims 2™ Multiplayer" shortcut to the desktop and Start menu.

**Requirements:** Windows 10 or 11, The Sims 2™ Legacy Collection installed through Steam.

## What the launcher does

- **Finds servers** on your local network, or joins one directly by its `IP:port`. It remembers the last addresses you used.
- **Checks compatibility** with each server: game version, mod version and the expansion packs the server accepts. If a server refuses some of your packs, they are turned off for that session only. Your game files are never changed.
- **Starts the game** with the right packs and hides itself while you play. It comes back when you quit the game.
- **Keeps the mod up to date** from this repository's releases. Every download is checked against its SHA-256 checksum before it is installed, and the mod is never replaced while the game is running.
- **Speaks** English, French, Spanish and German.

To be offered pre-release versions, start the launcher with `-prerelease`, for example by adding it at the end of a shortcut's target.

## Planned features

Where the mod is heading. Ticked items already work; the list may change with your feedback.

- [x] **Same game for everyone.** The launcher checks the game version, the mod version and the expansion packs before you join, so everyone plays with the same content.
- [ ] **One shared neighborhood.** Every player on a server plays in the same neighborhood, each with their own households, at the same time.
- [ ] **Lot ownership.** You claim a lot by playing it. Other players cannot enter or change it until you release it, even while you are offline. Apartment units are owned one by one.
- [ ] **Your saves stay safe.** Online play uses its own copy of the neighborhood, sent by the server. Your offline game and saves are never touched.
- [ ] **Dedicated server.** A separate program hosts the neighborhood. Find servers on your local network or join one by address.
- [ ] **Public server list**, to find servers outside your local network.

Not planned for now: two players on the same lot at the same time.

## Adding a language

1. Copy `launcher/src/i18n/en.json` to a new file named after the language code and translate the values.
2. Register it in `launcher/src/i18n/index.ts`.
3. Add the expansion pack names in that language in `launcher/src-tauri/src/packs.rs`.

The tests check that every language has the same keys as English.

## Contributing

Ideas, bug reports and comments are welcome in [Issues](https://github.com/irinacarlier/TS2MP/issues).

## License

TS2MP is free software under the [GNU General Public License v3.0](LICENSE).

This is an unofficial fan project, not affiliated with or endorsed by Electronic Arts or Maxis. The Sims is a trademark of Electronic Arts Inc. You need your own copy of the game to play.

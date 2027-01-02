<p>
  <img src="docs/images/launcher.png" width="100%" alt="The launcher. The number of players with a chart of the last day, example projects and servers as tiles with pictures, flags and players, and the selected project with a button for a quick start at the bottom.">
</p>

# OpenTrack launcher

**A launcher for game servers on [Crustline](https://github.com/crustline-org/crustline-core).** Players see your servers, sign in without a password and start the game with one click.

Use it as it is, put your name and colours on it, or take only the parts you like. No service of ours stands between you and your players.

> [!IMPORTANT]
> **This is an early version.** The launcher finds servers, signs in and starts games in our automatic checks. Nobody has played San Andreas through it yet. See [what is missing](#what-is-missing).

## Install it

Download it from the [releases](https://github.com/crustline-org/opentrack-launcher/releases):

| System | File |
|---|---|
| Windows 10 and 11 | `…_x64-setup.exe`. Windows asks for an administrator on the first start, to install the [Crustline service](#the-players-key). It also warns about an unknown publisher, because the files are not signed yet |
| Debian 12, Ubuntu 22.04 and newer | `…_amd64.deb` |
| Other Linux systems | `…_amd64.AppImage`. Make it executable and open it |

**The game is yours.** The launcher contains no game and downloads none. It looks for the one you have installed on your disks, and you can also choose the folder in the settings.

| Game | Windows | Linux |
|---|---|---|
| A console game of yours in a compatibility layer, as set in this repository | Yes, with the [starter](docs/branding.md#a-starter) of OpenTrack, which comes with the installer from the releases but is not in this repository, and a multiplayer module. The launcher can download FasterMP and AmericasM, and you install the others | No |
| San Andreas Multiplayer, [with one line in the brand](docs/branding.md#the-game) | Yes | With [Wine](https://www.winehq.org) |
| A game with the Crustline library | Yes | Yes |

## What players get

- **No account.** A key on the computer takes its place. Every server recognizes the player by it, and no two servers see the same one.
- **24 words instead of "forgot password".** They bring the player to another computer.
- **The game is found by itself**, wherever it is on the computer, and so are the compatibility layer and the multiplayer modules: Sawgrass, FasterMP, AmericasM, ReVIved-MP and VI-MP. The launcher starts the one that the chosen server needs.
- **A compatibility layer from a list.** If there is none, the player ticks those that the launcher should download. So far this is LARP More Better 0.8.1. The launcher also finds VODKA and others that the player has installed.
- **Modules come by themselves.** If FasterMP, AmericasM, ReVIved-MP or VI-MP is missing, the launcher offers to [download it](docs/branding.md#a-download) from the site of its authors. It uses only files that the authors have signed, or the exact version that we tried.
- **Projects and single servers in one list.** A project opens and shows its servers, and "Quick start" picks one with many players and free room.
- **A list that nobody can switch off.** It comes from several independent Hubs. Servers that the player knows work even if all Hubs are gone.
- **Updates with one click** on Windows. The launcher says when there is a new version, installs it and opens again.
- **Favourites, recent servers and bans** at hand, and filters by mode and module.
- **Clear answers.** A ban shows its reason. A server that needs another version of the game says so before the start.
- **The same list inside the game.** A game with the Crustline library can show these servers in the player's language and move to another one without a new start.

## The player's key

On Windows, the launcher never has the key of the player. The [Crustline service](https://github.com/crustline-org/crustline-core/blob/main/docs/player-keeper.md) holds it and signs in for the launcher, one server at a time.

- **The 24 words** are shown and entered only in the window of the service, which runs as an administrator. The launcher opens it but cannot read it.
- **Players from before** move there on the next start. They keep their accounts and need no words for it. The launcher then removes the key from its file.
- **A TPM 2.0 chip is required to play.** The launcher says so if the computer has none.
- **Removing the launcher** leaves the service and the player on the computer, because other launchers can use them. `crustline-chip.exe uninstall`, run as an administrator, takes the service out.

On Linux there is no such service yet. There, the launcher keeps the key in a file, and it does not ask for a chip.

## What you get

- **Your brand without a compiler.** Name, logo, theme, links and servers are in [one folder](docs/branding.md).
- **Only your servers, if you want.** Or every server of your game.
- **More than one way to start a game.** San Andreas Multiplayer, a console game in a compatibility layer, or [a game of your own](docs/branding.md#the-game).
- **English and Russian**, and other languages with one file each.

## Build it

You need [Rust](https://rustup.rs), [Node.js](https://nodejs.org) 22 and the [system libraries of Tauri](https://tauri.app/start/prerequisites/).

```sh
git clone https://github.com/crustline-org/opentrack-launcher
cd opentrack-launcher
npm install
npm run build
```

The installer is in `target/release/bundle`. On Windows, it contains the service, built from the revision of crustline-core that `Cargo.toml` names. `npm run dev` does not bring the service: to install it from there, put `crustline-chip.exe` beside the launcher in `target/debug`. [`brand/brand.json`](docs/branding.md) names the network and the Hubs that it asks first.

| To | Run |
|---|---|
| Open the launcher and see changes at once | `npm run dev` |
| Work on the interface in a browser, with invented servers | `npm run dev:page` |
| Check the interface | `npm run check` and `npm test` |
| Check the engine | `cargo test` |
| See which servers the Hubs in `brand.json` list | `cargo run -p opentrack-launcher-engine --example servers` |

## How it is built

```mermaid
flowchart LR
    brand["brand/<br/>name, look, servers"] --> engine
    page["src/<br/>the window, TypeScript"] <--> app["src-tauri/<br/>Tauri"]
    app <--> engine["crates/engine<br/>Rust"]
    engine --- client["crustline-client<br/>from crustline-core"]
    client <--> service["Crustline service<br/>holds the key (Windows)"]
    client <--> hubs["Hubs"]
    client <--> node["Node of the server"]
    engine --> game["The game"]
```

- **The engine does the work**, and the window only shows it. The rules of the network come from the same library as the terminal program, so there is only one place to check them.
- **The key stays in the service** on Windows, and in the engine on Linux. The game gets a token or a proof for one server, never the key. Only on Linux, the window of the launcher sees the recovery phrase while it is shown.
- **The window loads nothing from the internet.** It can only call the commands of the engine, and move and close itself. Pictures of servers come from the Hubs through the engine, which checks them.
- **What servers say about themselves is text**, never HTML, and characters that could disturb the list are removed.

## What is missing

- **Signed files.** Windows warns about an unknown publisher when you install the launcher yourself. Its [updates](docs/branding.md#updates) are signed with a key of our own.
- **Updates on Linux.** There, install a new version over the old one.
- **A start of the real San Andreas** through this launcher.
- **The service on Linux.** There, only the permissions of the file protect the key, and servers that ask for a chip do not let players in.
- **A try of the service on many real computers.** So far, automatic checks have used it.
- **A try of FasterMP, AmericasM, ReVIved-MP and VI-MP with this launcher.** Automatic checks start an invented module in their way. They need a layer that loads modules: VODKA, or LARP More Better 0.8.1, for which the starter has the folder `mods` of the layer lead to the module. Nobody has tried them in LARP More Better yet.
- **A download of Sawgrass.** Players install it themselves.
- **The build that a FasterMP server needs.** The servers do not announce it yet, so players get the newest one. FasterMP itself changes to another build if the server refuses it.

## License

[Apache-2.0](LICENSE), like the Crustline node. The license does not cover the name and the logo of Crustline.

The files in the folder `opentrack` of the installer, the module that shows the servers in the game, are closed source and not under this license.

# Make it your launcher

Everything that belongs to a server owner is in the folder [`brand`](../brand). The launcher reads it at every start, so you can try changes without building anything.

## In five steps

1. **Name it.** Set `name`, and set `id` to something that is only yours, such as `com.example.launcher`.
2. **Choose the network.** Keep `network` and `hubs` to be part of ours, or set your own with at least one address in `hubs`. The launcher finds more Hubs by itself.
3. **List your servers.** Put their ServerIDs into `servers`. `crustd id` prints the one of a node. With an empty list, the launcher shows every server of the game.
4. **Give it your look.** Replace `logo.svg` and `icon.svg`, and choose a `theme` and an accent colour.
5. **Build the installer** with `npm run build`, as the [README](../README.md#build-it) describes.

> [!WARNING]
> **Never change `id` after your first release.** It names the folder with the key of the player. With another `id`, every player starts as a stranger and has to enter the recovery phrase.

## The file `brand.json`

Editors that know JSON Schema check the file while you type. If something is wrong, the launcher says which field it is.

| Field | Meaning |
|---|---|
| `name` | Name of the launcher and its window |
| `id` | 3 to 64 letters, digits, dots or dashes |
| `scheme` | Beginning of the [links](#links-from-a-site) that open the launcher, such as `opentrack`. It belongs to one launcher on a computer, so choose your own |
| `tagline` | Line beside the number of players if there is no chart, by language: `{"en": "…"}` |
| `logo`, `background` | A square sign beside the name, and a picture behind the servers. SVG, PNG, JPEG or WebP files in this folder, up to 8 MB. While players wait, the ring of OpenTrack opens and turns. With another logo there is only text |
| `theme`, `colors` | See [below](#colours) |
| `links` | Buttons at the end of the settings: `{"label": "Forum", "url": "https://…"}`. With a picture, `"icon": "forum.png"`, the button is also at the top of the window |
| `network` | 16 hexadecimal digits |
| `hubs` | `https://192.0.2.1:8443#<HubID>`. With the HubID, nobody else can answer in its place |
| `servers` | ServerIDs in the order in which players see them |
| `approved` | Instead of `servers`, [a list that you sign](#a-list-that-you-can-change) |
| `outside` | `{"owners": "https://…"}` shows [servers without a node](#servers-without-a-node) |
| `history` | `https://` address of a collector that publishes how many players there were. Without it, there are no charts |
| `updates` | See [below](#updates). Without it, players install new versions themselves |
| `game` | See [below](#the-game) |
| `allow_networks` | For tests in a local network, such as `["192.168.1.0/24"]` |

## Colours

Set `theme` to `dark`, `blue` or `light`. Then change single colours, for example only `accent` and `on-accent`:

```json
"theme": "dark",
"colors": { "accent": "#f0b35a", "on-accent": "#241503" }
```

| Name | Used for |
|---|---|
| `background` | The window behind everything |
| `panel`, `surface` | The rows at the top and bottom with the cards, and the open project with dialogs |
| `line`, `line-strong` | Borders |
| `text`, `muted` | Important and less important text |
| `accent`, `on-accent` | Charts, borders of what is selected and, a little darker, the main button. The text on it |
| `highlight` | The selected entry of the menu and of the list |
| `good`, `warning`, `bad` | Checks, warnings and bans. `good-back` and so on are the areas behind them |

## Updates

On Windows, the launcher looks for a newer version of itself at the start and every four hours, and offers it to the player. It installs only what you have signed, and only as the version that you have signed.

1. **Make a key** with `npx @tauri-apps/cli signer generate -w updates.key`, and choose a password. Keep a copy of both in another place. Without them, launchers that players have already installed can never be updated again.
2. **Name it in the brand.** `key` is the content of `updates.key.pub`:

   ```json
   "updates": {
     "from": "https://github.com/example/launcher/releases/latest/download/latest.json",
     "key": "dW50cnVzdGVk…"
   }
   ```
3. **Let GitHub sign.** In the settings of your repository, make the environment `release`, only for the branch `main`, with the secrets `UPDATE_KEY` (the content of `updates.key`) and `UPDATE_KEY_PASSWORD`.
4. **Publish.** Raise `version` in `Cargo.toml`, write `docs/releases/VERSION.md` and run the workflow "Release".

An update replaces the files that its installer contains, a starter in `extra` too, and leaves all others.

**The starter of OpenTrack** is closed, so its files are not in this repository. They wait in a release of their own, and `module.sha256` names exactly the ones that belong to the next version. The workflow takes no others. To change them:

1. Put the sums of the new files into `module.sha256`.
2. Make a release with the files. Its name is `module-` with the first 12 characters of `sha256sum < module.sha256`. Keep it as a draft, or mark it as a pre-release, because launchers look for updates at the latest release.

> [!NOTE]
> A player who opens a new installer by hand is asked whether to remove the old version first. That also removes a starter that came with the old installer.

## The game

**San Andreas Multiplayer.** The launcher starts the open.mp launcher or SA-MP, whichever the player has. Your server needs the [Crustline component for open.mp](https://github.com/crustline-org/crustline-core/blob/main/adapters/open-mp/README.md).

```json
"game": { "id": "mp.open", "start": { "kind": "san-andreas" } }
```

**Your own game.** It has to contain the [Crustline library](https://github.com/crustline-org/crustline-core/blob/main/docs/sdk.md).

```json
"game": {
  "id": "org.example.game",
  "start": {
    "kind": "program",
    "program": "my-game.exe",
    "arguments": ["--windowed"],
    "directory": "game",
    "setup": "setup.json"
  }
}
```

| Field | Meaning |
|---|---|
| `directory` | Folder of the game, beside the launcher. Without it, the launcher looks for the game on the disks of the player |
| `setup` | File in the folder `brand` that [says which servers fit](https://github.com/crustline-org/crustline-core/blob/main/docs/sdk.md#say-which-games-fit). With it, players do not end up on servers where they cannot play |

**A game in a compatibility layer.** Some games run only with a program that stands between them and the computer. The player installs that program and the game. The launcher finds the layer, passes it the game and loads your library.

```json
"game": {
  "id": "org.example.game",
  "start": {
    "kind": "layer",
    "program": "title.exe",
    "module": "module/my-library.dll",
    "layers": [
      {
        "name": "Example Layer",
        "program": "Example/bin/example.exe",
        "arguments": ["run", "{game}"],
        "environment": { "EXAMPLE_DATA": "{home}/data" }
      }
    ]
  }
}
```

| Field | Meaning |
|---|---|
| `program` | The file by which the launcher finds the game on the disks of the player. Without it, the launcher takes any game for an Xbox console, because each has a `MicrosoftGame.Config` with its name and its program |
| `module` | Your library, beside the launcher. Without it, the game has to contain the library already |
| `starter` | Your own program, [instead of a library](#a-starter) |
| `environment` | Variables that your library or your starter reads |
| `arguments` | For a layer that the player adds and you do not list. `["run", "{game}"]` if you leave it out |
| `layers` | What to look for, the best one first. Players can choose another one or add their own in the settings |

For each layer:

| Field | Meaning |
|---|---|
| `program` | Where it is in the usual folders for programs |
| `unpacked` | `true` if it has no installer. `Example` then also finds a folder `Example-1.2` in the downloads and beside the game |
| `with` | A second file that must be there, if different layers use the same names |
| `note` | A few words beside the name, such as the graphics cards it is for |
| `folders` | Variables with folders of the layer, such as `{ "EXAMPLE_DLSS": "dlss" }`. They are set only if the folder is there |
| `choices` | What the player has chosen in the layer's own launcher, so that the game looks the same from here. `file` is a JSON file in `%APPDATA%`. Each of the `values` has a `field`, such as `launch.resolution`, an `argument` or a `variable` for the layer, and what is `usual` without a choice. `{screen}` is the size of the screen, at most 1920x1200. Put `{choices}` where the arguments belong |
| `modules_variable` | The variable with the folder of modules, if the layer loads them itself. Otherwise the launcher loads your library before the layer runs, which works only on Windows |
| `modules_link` | Instead of `modules_variable`, for a layer that loads modules only from a `folder` of its own, such as `mods` in `{home}`. Your starter has it lead to the module while the game runs. The `environment` in it then takes the place of the same variables of the layer |

`{game}` is the path of the game, and `{home}` the folder of the layer. The launcher downloads no games, and a layer or a module only if its `download` says from where.

`download` of a layer is an [archive](#a-download), for a layer that is `unpacked`. `program` and `with` then name files in it, without the folder around everything. The launcher shows all layers with a download in a list, and the player chooses. It does so once at the start if there is no layer, and later on the page with the modules and in the settings. Each version lies in a folder of its own beside the player's settings, and a layer that the player has installed is never changed.

A newer version of a layer comes to the players with a release of your launcher that names it, so they only get versions that you have tried. The launcher then offers it to those who have downloaded an older one, once at the start and later in the same places. List in `keep` what the layer writes into its own folder, such as `["data", "settings.toml"]`: the new version gets a copy, and the old one stays as it is.

### A starter

A starter is a program of yours that starts the layer, shows the servers inside the game and signs the player in by itself. The launcher then also offers to open the game without a server.

```json
"starter": {
  "program": "starter/my-starter.exe",
  "arguments": ["--extra", "1"],
  "clients": [
    {
      "name": "Example MP",
      "game": "org.example.game",
      "file": "my-client.dll",
      "arguments": ["--client", "{file}"],
      "is_loaded_by_starter": true
    }
  ]
}
```

Put your starter with everything it needs into a folder `extra` at the top of this repository, here as `extra/starter/my-starter.exe`. `npm run build` packs the contents of `extra` into the installer, beside the launcher. Git ignores the folder.

`clients` are the modules that connect the game with servers. The player brings them, and the launcher finds them on the disks. It uses the copy that the player has chosen, then the one in its own folder, then the newest one. With several modules, the list shows the servers of all of them, and only the module of the chosen server goes into the game.

| Field | Meaning |
|---|---|
| `name` | What players call it. The settings remember it, so do not change it after your first release |
| `game` | The `id` of the game that its servers announce |
| `file` | The file by which it is found |
| `with` | Files that must be in the same folder too |
| `arguments` | For your starter. `{file}` is the path of the file, and `{folder}` its folder |
| `modules` | The folder with the module itself, if it is another one than that of `file` |
| `is_loaded_by_starter` | `true` if your starter can load it into any layer. Otherwise it works only with a layer that has a `modules_variable` or a `modules_link` |
| `download` | Where the launcher can get the module. Without it, the player installs it |

#### A download

If the module is not on the computer, the launcher offers to download it. It does so once at the start, in one dialog with all modules that are missing, and again when the player joins a server that needs it. It always asks first and says what comes from where, and how large it is.

```json
"download": {
  "kind": "fastermp",
  "from": "https://fastermp.app/downloads",
  "key": "4ff860b1fac61cad8bddc5d74929ec740df2a81506e20d71ad8309efe26e0377",
  "oldest": 193
}
```

| Field | Meaning |
|---|---|
| `kind` | How the authors publish their files. `fastermp`, `americasm`, `vimp` or `archive` |
| `from` | Over HTTPS. For `fastermp`, the folder with `update.json`. For `americasm`, the repository with the releases, such as `https://git.gtahub.st/Vonsek/AmericasM`. For `vimp`, the one on GitHub. For `archive`, the file itself |
| `key` | Their public key. The launcher uses only files that they have signed with it |
| `oldest` | The oldest version that a server can ask for, because old ones have known mistakes. A number for `fastermp`, and three such as `"6.0.0"` for the others |

An `archive` is one ZIP file, for authors who do not sign. It has no `key` and no `oldest`, but these:

| Field | Meaning |
|---|---|
| `version` | Such as `"0.1.463"` |
| `size` | Of the file, in bytes |
| `sha256` | Of the file. The launcher uses no other one, so players get exactly the version that you have tried |

Players get a newer one with the next release of your launcher. If everything in the archive is in one folder, that folder is left out.

- **No server and no Hub can name an address or a key.** Both come only from your brand. A server can say in its announcement which version it needs, as the `component` of its [`compat`](https://github.com/crustline-org/crustline-core/blob/main/crates/crustline-core/src/compat.rs): with the `name` of the module, and build 214 of FasterMP as version `214.0.0`. Without a `max`, or without any of it, the player gets the newest version.
- **Each version has its own folder** in the data of the launcher, below `modules`, so servers with different versions do not disturb each other. A version stays there until somebody deletes its folder.
- **Updates.** FasterMP updates itself. For the others, the launcher looks before each start whether there is a newer version, and the player can also play without it.
- **A copy of the player's own comes first.** The launcher neither changes nor checks it.

The starter gets these arguments, then your own, then `--report --` and the command of the layer:

| Argument | Meaning |
|---|---|
| `--network`, `--hubs` | As in `brand.json`. Hubs have commas between them |
| `--game`, `--title` | The `game` of the module, and the path of the program of the game |
| `--nickname` | What the player wants to be called |
| `--history` | As in `brand.json`, if it is there |
| `--approved` | A file with [your signed list](#a-list-that-you-can-change), if `approved` is there. Check its signature, because anybody can change the file |
| `--outside` | No value. Only if `outside` is there: the list in the game shows servers without a node too |
| `--join` | ServerID, or the number of a [server without a node](#servers-without-a-node), if the player has chosen a server in the launcher |
| The `arguments` of the module | See above |
| `--mods-variable` | The `modules_variable` of the layer, if it has one and the starter loads the module |
| `--mods-link`, `--mods-from` | The folder of the `modules_link`, and the one with the module to which it has to lead while the game runs. Only if the layer has one and the starter does not load the module |
| `--name` | The `name` of the module. Only if there are several |
| `--also` | One for each other module: its `name` and `game` as JSON in one line, with the `arguments` and the `environment` that it needs instead of those of the first one. Both are missing if the module is not on the computer or the layer cannot load it |

With `--also`, the starter can show the servers of all modules and start the game again with another module when the player moves.

It writes one line to its standard output for each step: `finding`, `signing-in`, `starting` and `running`. If something is wrong, it writes `problem`, one of `no-chip`, `no-player`, `not-found`, `refused`, `not-ready` (the owner has not finished setting up the server), `incomplete` (something for joining is missing) and `unreachable`, and a text for the player, and ends with a code other than 0. The starter runs until the player leaves the game.

A newer launcher may pass arguments that your starter does not know. Do not ignore them: end with the code 2 and write `unexpected argument '--name'` to the standard error output, as clap does in Rust. The player then reads that the module is too old.

## A list that you can change

Anybody can put a server into the network and claim any number of players for it. With `servers`, your players see only what you have chosen, but each change needs a new release. With `approved`, you sign the list, and launchers get the new one within minutes:

```json
"approved": {
  "from": ["https://example.org/approved.json"],
  "keys": ["036254a820fb82e2903ee154455875d230429efdbe0ebb055fbcafbc2da950318e"],
  "file": "approved.json"
}
```

| Field | Meaning |
|---|---|
| `from` | Where the newest list is. The launcher also asks each of `hubs`, which can [carry the list](https://github.com/crustline-org/crustline-core/blob/main/crates/crustline-hub/README.md#the-list-of-approved-servers). One place is enough, and `from` may be empty. None of them can change the list, only hold back a newer one |
| `keys` | P-256 keys of those who may sign, as SEC1 in hexadecimal digits. One signature is enough, so a second key can be a spare one |
| `file` | A copy in the folder `brand`, for players who can reach none of these places |

[`crust-release approve`](https://github.com/crustline-org/crustline-core/blob/main/release/README.md#approved-servers) signs the list. A launcher never goes back to an older list, and keeps the last one for a start without them. **Without any list it shows no server**, so sign the first one before the release.

The list says which servers are shown and in which order. It can also have a card for each server with the hashes of the pictures that you have approved, or put in their place. No other picture of that server is shown. The texts are the word of the server, unless the card has another one.

With `open`, the list also lets in servers that it does not name. They appear at once, with their own texts, but without pictures and below those that you have approved. A new server with the name of one in the list is not shown until you decide about it. The servers in `refused` are never shown. Their owners can come back with a new identity, so look at new servers from time to time.

If a card names a picture that no Hub has, the launcher looks for a file with its SHA-256 as the name in the folder `pictures` beside each address of `from`. The list can also name other folders, such as that of a CDN, which are asked first.

## Links from a site

With `"scheme": "example"`, the installer tells the system that links such as `example://server/<ServerID>` belong to the launcher. The link opens it, or brings the open one to the front, and shows the server with its button to join. The number of a [server without a node](#servers-without-a-node) works as well. The game does not start by itself, because any site can have such a link. On Linux, only the `.deb` package does this.

## Servers without a node

Most servers of a multiplayer run no node yet. With `outside`, the launcher shows them in a section of their own, below the others. Names, pictures, modes, languages and descriptions come from there too, so nobody has reviewed them. Servers that need a password are shown, but cannot be joined from here. The Hubs in `hubs` [take them from the official lists](https://github.com/crustline-org/crustline-core/blob/main/crates/crustline-hub/README.md#servers-without-a-node) of the multiplayers. Only Hubs with a HubID are asked, because this list is not signed.

Players enter such a server in the ordinary way of its multiplayer: nobody signs in, and bans of Crustline do not count. The launcher says so. `owners` is the page that the button *This is my server* opens.

Each of these servers has a number that looks like a ServerID: the SHA-256 of `opentrack outside server v1`, its game and its address, with a line break between them. To hide one, put its number into `refused` of your list. A server with a node that is in your list takes the place of the one with the same address.

## Change more than the brand

The window and the work behind it are separate, so you can replace one and keep the other.

| You want to | Change |
|---|---|
| Move or restyle things | [`src/styles.css`](../src/styles.css) |
| Add a language | A file in [`src/locales`](../src/locales), named in [`src/texts.ts`](../src/texts.ts) |
| Build another interface | Everything in [`src`](../src). [`src/engine.ts`](../src/engine.ts) lists what you can ask the engine |
| Use another framework | Write your own window around the Rust library in [`crates/engine`](../crates/engine) |

`npm run dev:page` opens the interface in a browser with invented servers. [`src/demo.ts`](../src/demo.ts) says how to see the rarer states.

The license lets you change and distribute the launcher, also without publishing your changes. It gives no right to the name and the logo of Crustline, so use your own.

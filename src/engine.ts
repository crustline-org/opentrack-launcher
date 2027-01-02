// The engine behind the window, as `src-tauri/src/main.rs` offers it.
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Channel, invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export interface Look {
  name: string;
  tagline: Record<string, string>;
  logo: string | null;
  background: string | null;
  theme: "dark" | "blue" | "light";
  colors: Record<string, string>;
  /** Those with an icon are also at the top of the window. */
  links: { label: string; url: string; icon: string | null }[];
  /** For the owners of servers without a node, if those are shown. */
  for_owners: string | null;
  is_configured: boolean;
  has_own_servers: boolean;
  asks_for_game: boolean;
  uses_layers: boolean;
  /** The layers that the brand describes. `clients` names the modules that work with it, or is `null` if all do. */
  layers: { name: string; note: string; has_download: boolean; clients: string[] | null }[];
  /** The modules that connect the game with servers, and the game of those servers. */
  clients: { name: string; game: string; has_download: boolean }[];
  /** There are charts of how many players there were. */
  has_history: boolean;
  /** The game shows the servers itself and can start without one. */
  starts_alone: boolean;
}

export interface Settings {
  nickname: string;
  language: string | null;
  game_directory: string | null;
  layer: string | null;
  added_layers: string[];
  /** Files of modules that the player has chosen, by the names of the modules. */
  clients: Record<string, string>;
  /** Names of the modules that were offered for download, to ask only once. */
  offered: string[];
  phrase_saved: boolean;
}

/** A compatibility layer on this computer. */
export interface Layer {
  program: string;
  name: string;
  note: string;
  is_ready: boolean;
  is_chosen: boolean;
}

export interface Game {
  directory: string;
  name: string;
  is_chosen: boolean;
}

/** What is on this computer and needed to play. */
export interface Installed {
  games: Game[];
  layers: Layer[];
  /** Newer versions of layers that the launcher has downloaded. */
  layer_updates: { name: string; version: string }[];
  /** Every module of the brand, and where copies of it are. The first one is used. */
  clients: { name: string; files: string[]; is_downloaded: boolean }[];
  is_complete: boolean;
}

export interface Player {
  /** `unmoved`: the launcher holds the player from before, and the service should. */
  state: "missing" | "unmoved" | "ready";
  /** The Crustline service holds the player, and only its own window shows the words. */
  in_service: boolean;
  has_chip: boolean;
  settings: Settings;
}

export interface Server {
  id: string;
  name: string;
  players: number | null;
  max_players: number | null;
  /** How many wait for a free place. */
  queue: number | null;
  /** Says which module it needs. */
  game: string;
  /** The project to which it belongs. */
  project: string | null;
  hubs: number;
  is_saved: boolean;
  /** From the official list of its multiplayer. It runs no node, so nobody signs in. */
  is_outside: boolean;
  /** It lets in only who knows a password, for which nobody asks here. */
  is_locked: boolean;
  /** Codes such as `en`, the main one first. */
  languages: string[];
  mode: string | null;
  summary: string | null;
  /** SHA-256, for `picture`. */
  picture: string | null;
  is_favourite: boolean;
  /** In Unix milliseconds. */
  played: number | null;
  ban: { text: string; at: number } | null;
  fit: "yes" | "no" | "unknown";
  reasons: string[];
}

/** Several servers that belong together. */
export interface Project {
  id: string;
  name: string;
  languages: string[];
  mode: string | null;
  summary: string | null;
  picture: string | null;
  is_favourite: boolean;
}

/** Average numbers of players, oldest first. Times are in milliseconds. */
export interface Series {
  from: number;
  step: number;
  /** `null` where nothing was measured. */
  players: (number | null)[];
}

/** All servers together. */
export interface Totals {
  day: Series;
  week: Series;
  /** Only the servers with a node, or `null` if nobody measured that. */
  connected: { day: Series; week: Series } | null;
}

export interface Problem {
  code: string;
  detail: string;
}

export interface ServerList {
  servers: Server[];
  projects: Project[];
  asked: number;
  problem: Problem | null;
}

export type Stage = "signing_in" | "starting" | "running";

/** A module or a layer that the launcher can download. */
export interface Offer {
  name: string;
  /** Such as `214` or `6.4.0`. */
  version: string;
  /** The site of its authors. */
  site: string;
  /** In bytes, if the site says so. */
  size: number | null;
  /** The authors sign their files. Otherwise the brand says which one it is. */
  is_signed: boolean;
}

/** In bytes. */
export interface Progress {
  done: number;
  total: number | null;
}

/** What this launcher is. */
export interface Version {
  number: string;
  /** The start of its commit, or empty if that is not known. */
  build: string;
  /** Published, and not built to try something. */
  is_release: boolean;
  updates_itself: boolean;
}

/** A newer version of the launcher itself. */
export interface NewLauncher {
  version: string;
}

/** Every call fails with a `Problem`. */
export interface Engine {
  look(): Promise<Look>;
  player(): Promise<Player>;
  /** Only with a service. Opens its window, and returns when that is closed. */
  openWords(): Promise<void>;
  /** This and the next two: only without a service. */
  createPlayer(): Promise<void>;
  restorePlayer(phrase: string): Promise<void>;
  phrase(): Promise<string>;
  changeSettings(settings: Settings): Promise<void>;
  /** What is known. With `search`, looks through the disks first. */
  installed(search: boolean): Promise<Installed>;
  /** The game in this folder, or `null` if there is none that fits. */
  gameIn(directory: string): Promise<Game | null>;
  /** The file of this module in the folder or below, or `null` if it is not there. */
  clientIn(name: string, directory: string): Promise<string | null>;
  servers(): Promise<ServerList>;
  /** A `data:` address, or `null` if nobody has the picture. */
  picture(hash: string): Promise<string | null>;
  /** All servers together. */
  history(): Promise<Totals | null>;
  /** The last day of these servers together. */
  serverHistory(servers: string[]): Promise<Series | null>;
  /** For a server or a project. */
  setFavourite(server: string, isFavourite: boolean): Promise<void>;
  /** In milliseconds, or `null` if the server does not answer. */
  ping(server: string): Promise<number | null>;
  /**
   * Without a server, the player chooses in the game. Only if `starts_alone`,
   * and then `client` names the module.
   */
  play(
    server: string | null,
    client: string | null,
    acceptUnknown: boolean,
    onStage: (stage: Stage) => void,
  ): Promise<void>;
  /** What `download` would bring, after `play` has failed with `client_to_download`. */
  offer(server: string | null, client: string | null): Promise<Offer>;
  /** A newer version of a module that was downloaded before, or `null`. */
  update(server: string | null, client: string | null): Promise<Offer | null>;
  /** Only after the player has agreed. Returns the file that is now there. */
  download(server: string | null, client: string | null, onProgress: (progress: Progress) => void): Promise<string>;
  /** What `downloadLayer` would bring. */
  layerOffer(name: string): Promise<Offer>;
  /** Downloads a compatibility layer and returns its program. */
  downloadLayer(name: string, onProgress: (progress: Progress) => void): Promise<string>;
  stopDownload(): Promise<void>;
  version(): Promise<Version>;
  /** `null` if this is the newest version, or if the brand has no updates. */
  newLauncher(): Promise<NewLauncher | null>;
  /** Installs what `newLauncher` has found. The launcher closes and opens again. */
  installLauncher(onProgress: (progress: Progress) => void): Promise<void>;
  chooseDirectory(): Promise<string | null>;
  chooseProgram(): Promise<string | null>;
  /** The server of a link that a site has opened, or `null`. Each one is told once. */
  wantedServer(): Promise<string | null>;
  /** Calls back when there is another one. */
  onWanted(callback: () => void): void;
  /** A link of the brand, or the page for owners without an index. */
  openLink(index: number | null): Promise<void>;
}

const real: Engine = {
  look: () => invoke("look"),
  player: () => invoke("player"),
  openWords: () => invoke("open_words"),
  createPlayer: () => invoke("create_player"),
  restorePlayer: (phrase) => invoke("restore_player", { phrase }),
  phrase: () => invoke("phrase"),
  changeSettings: (settings) => invoke("change_settings", { settings }),
  installed: (search) => invoke("installed", { search }),
  gameIn: (directory) => invoke("game_in", { directory }),
  clientIn: (name, directory) => invoke("client_in", { name, directory }),
  servers: () => invoke("servers"),
  picture: (hash) => invoke("picture", { hash }),
  history: () => invoke("history"),
  serverHistory: (servers) => invoke("server_history", { servers }),
  setFavourite: (server, isFavourite) => invoke("set_favourite", { server, isFavourite }),
  ping: (server) => invoke("ping", { server }),
  play: (server, client, acceptUnknown, onStage) =>
    invoke("play", { server, client, acceptUnknown, onStage: new Channel(onStage) }),
  offer: (server, client) => invoke("offer", { server, client }),
  update: (server, client) => invoke("update", { server, client }),
  download: (server, client, onProgress) =>
    invoke("download", { server, client, onProgress: new Channel(onProgress) }),
  layerOffer: (name) => invoke("layer_offer", { name }),
  downloadLayer: (name, onProgress) => invoke("download_layer", { name, onProgress: new Channel(onProgress) }),
  stopDownload: () => invoke("stop_download"),
  version: () => invoke("version"),
  newLauncher: () => invoke("new_launcher"),
  installLauncher: (onProgress) => invoke("install_launcher", { onProgress: new Channel(onProgress) }),
  chooseDirectory: () => invoke("choose_directory"),
  chooseProgram: () => invoke("choose_program"),
  wantedServer: () => invoke("wanted_server"),
  onWanted: (callback) => void listen("wanted", callback),
  openLink: (index) => invoke("open_link", { index }),
};

/** The window has no frame from the system. In a browser, the tab has one. */
export const windowControls = {
  minimize: async () => (isTauri() ? getCurrentWindow().minimize() : undefined),
  maximize: async () => (isTauri() ? getCurrentWindow().toggleMaximize() : undefined),
  close: async () => (isTauri() ? getCurrentWindow().close() : undefined),
};

/** In an ordinary browser, the page works with invented servers. */
export async function connect(): Promise<Engine> {
  if (isTauri()) return real;
  const { demo } = await import("./demo");
  return demo(new URLSearchParams(location.search));
}

export function toProblem(error: unknown): Problem {
  if (typeof error === "object" && error !== null && "code" in error && "detail" in error) {
    return error as Problem;
  }
  return { code: "other", detail: String(error) };
}

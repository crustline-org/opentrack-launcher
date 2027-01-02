// An engine with invented servers, to work on the interface in a browser:
// `npm run dev:page`, then http://localhost:1420/?player
//
//   ?player        somebody has played before
//   ?service       the Crustline service holds the player, as on Windows
//   ?service=move  the launcher holds a player that has to move there
//   ?nochip        the computer has no TPM 2.0 chip
//   ?theme=blue    another theme, or light
//   ?nogame        no game is installed
//   ?plain         the game needs no compatibility layer and no module
//   ?layers=none   no compatibility layer is found
//   ?layers=old    a newer version of a downloaded layer is out
//   ?nomodule      no multiplayer module is found
//   ?search        the first start, when the disks are looked through
//   ?wrongfolder   the module is not in the folder that the player chooses
//   ?state=empty   no server is online
//   ?state=offline no Hub answers
//   ?download      the module has to be downloaded, =fails, or there is an =update
//   ?offer         missing modules are offered at the start, with ?nomodule all
//   ?launcher      a newer launcher is there, =fails if it cannot be installed,
//                  =unknown if the site does not answer
//   ?release       a published launcher and not a trial build
//   ?server=ID     a site has opened the launcher at this server, =outside or =project
//                  for one of those, =gone for one that is not in the list
//   ?outside=400   few servers with a node, and so many more without one
//   ?play=CODE     starting a game fails with this problem
import brand from "../brand/brand.json";
import { art } from "./art";
import type { Engine, Installed, Look, Player, Problem, Project, Series, Server, ServerList } from "./engine";

const PHRASE = Array.from({ length: 24 }, (_, index) => `example${index + 1}`).join(" ");
const DELAY = 350;

const DAY = 86_400_000;
const NOW = Date.now();
const id = (index: number, end: string) =>
  `${index.toString(16).padStart(4, "0")}${(index * 7919).toString(16).padStart(4, "0")}`.padEnd(64, end);

/** Ends the number of a square picture. */
const LOGO = "b";

/** A project, or a server on its own if it has one place for each of its players. */
interface Invented {
  name: string;
  summary: string;
  mode: string;
  /** Number of the module in the brand. */
  client: number;
  players: number;
  places: number;
  servers: number;
  languages: string[];
  hasPicture?: boolean;
  rest?: Partial<Server>;
}

const INVENTED: Invented[] = [
  { name: "Pinewood Roleplay", summary: "Jobs, families and a town that never sleeps", mode: "Roleplay", client: 0, players: 13_824, places: 24_000, servers: 24, languages: ["en", "de"], rest: { played: NOW - DAY } },
  { name: "Побережье", summary: "Жизнь у моря: работа, банды, свой бизнес", mode: "Roleplay", client: 1, players: 7832, places: 14_000, servers: 14, languages: ["ru", "uk"] },
  { name: "Northgate Drift", summary: "Drift tracks through the neon city", mode: "Racing", client: 2, players: 6185, places: 12_000, servers: 12, languages: ["en"] },
  { name: "Hafenstadt", summary: "Hafenstadt mit Polizei, Zoll und Schmugglern", mode: "Roleplay", client: 0, players: 5325, places: 8000, servers: 8, languages: ["de"] },
  { name: "Nocne Miasto", summary: "Miasto po zmroku, gangi i policja", mode: "Roleplay", client: 3, players: 3658, places: 7000, servers: 7, languages: ["pl", "en"] },
  { name: "Swamp Runners", summary: "Airboats, mud and night races", mode: "Racing", client: 0, players: 2300, places: 3000, servers: 1, languages: ["en"] },
  { name: "Costa Clara", summary: "Playa, familias y negocios", mode: "Roleplay", client: 2, players: 2232, places: 4000, servers: 4, languages: ["es", "en"] },
  { name: "Тихий берег", summary: "Спокойная игра без банд", mode: "Roleplay", client: 0, players: 2061, places: 3000, servers: 6, languages: ["ru", "uk"], hasPicture: false, rest: { is_favourite: true } },
  { name: "Redrock Survival", summary: "Little water, many wolves", mode: "Survival", client: 1, players: 1970, places: 4000, servers: 8, languages: ["en"] },
  { name: "Sahil", summary: "Sahilde yeni bir hayat", mode: "Roleplay", client: 1, players: 1551, places: 2700, servers: 9, languages: ["tr"] },
  { name: "Azur Riviera", summary: "La côte, ses villas et ses affaires", mode: "Roleplay", client: 3, players: 1155, places: 2500, servers: 5, languages: ["fr"] },
  { name: "Harbor City Freeroam", summary: "Open islands, boats and no rules", mode: "Freeroam", client: 2, players: 1000, places: 1000, servers: 1, languages: ["en", "es"], rest: { queue: 34 } },
  { name: "Harbor Heist", summary: "Four players, one vault", mode: "Heists", client: 1, players: 500, places: 500, servers: 1, languages: ["en"] },
  {
    name: "Mokřady",
    summary: "Bažiny, lov a málo zásob",
    mode: "Survival",
    client: 0,
    players: 285,
    places: 300,
    servers: 1,
    languages: ["cs"],
    rest: { ban: { text: "you are banned from this server for another 19 days: Speed hack", at: NOW - 2 * DAY } },
  },
  { name: "Violet Bay Stunts", summary: "", mode: "Stunts", client: 0, players: 88, places: 300, servers: 1, languages: ["pt"], rest: { fit: "no", reasons: ['the server speaks "example" 3 to 4, not "example" 2'] } },
];

const GAMES = brand.game.start.starter.clients;
const PROJECTS: Project[] = [];
const SERVERS: Server[] = INVENTED.flatMap((invented, index) => {
  const { name, summary, mode, languages, client, rest = {} } = invented;
  const about = { summary: summary || null, mode, languages, picture: invented.hasPicture === false ? null : id(index, "f"), is_favourite: false };
  const project = invented.servers > 1 ? id(index, "a") : null;
  if (project) PROJECTS.push({ id: project, name, ...about });
  const places = invented.places / invented.servers;
  let left = invented.players;
  return Array.from({ length: invented.servers }, (_, place) => {
    const isLast = place === invented.servers - 1;
    // The first ones are full, and the others have fewer and fewer players.
    const players = isLast ? Math.min(left, places) : Math.min(places, Math.round((left / (invented.servers - place)) * 1.7));
    left -= players;
    return {
      id: id(index * 100 + place, "0"),
      name: project ? `${name} ${place + 1}` : name,
      players,
      max_players: places,
      queue: project && players === places ? 34 - place : 0,
      game: GAMES[client]!.game,
      project,
      hubs: 3,
      is_outside: false,
      is_locked: false,
      is_saved: index % 3 === 0 && place === 0,
      played: null,
      ban: null,
      fit: "unknown" as const,
      reasons: [],
      ...about,
      languages: project ? [languages[place % languages.length]!] : languages,
      ...(place === 0 ? rest : {}),
    };
  });
});

/** From the lists of their multiplayers. */
const OUTSIDE: Server[] = (
  [
    ["Порт Юг RP", "app.fastermp", 113, 1000, false, "Roleplay", ["ru"], "Экономика, работы, полиция и EMS. Голосовой чат рядом, обучение новичков и автошкола"],
    ["Ocean Mile", "app.vimp", 98, 255, true, null, [], null],
    ["Bairro Alto RP", "app.fastermp", 61, 512, false, "Roleplay", ["pt"], "Empregos, casas e facções. Comece com $1M"],
    ["Night Shift", "app.fastermp", 47, 100, false, "Freeroam", ["en", "de"], "Free roam with friends, all cars unlocked"],
    ["Гонки у моста", "app.vimp", 20, 64, false, "Racing", ["ru"], null],
    ["Capture Point", "app.vimp", 16, 16, false, "PvP", [], null],
    ["Quiet Bay", "app.fastermp", 0, 64, false, "Co-op", ["en"], "Play the story together"],
    ["Пустошь", "app.vimp", 0, 32, false, null, ["ru"], null],
  ] as const
).map(([name, game, players, max_players, is_locked, mode, languages, summary], index) => ({
  id: id(index, "e"),
  name,
  game,
  players,
  max_players,
  queue: 0,
  project: null,
  hubs: 0,
  is_saved: false,
  is_outside: true,
  is_locked,
  languages: [...languages],
  mode,
  summary,
  // Only one of the lists has them.
  picture: game === "app.fastermp" ? id(index, LOGO) : null,
  is_favourite: false,
  played: null,
  ban: null,
  fit: "unknown",
  reasons: [],
}));

/** More people in the evening than in the morning, with a gap where nothing was measured. */
function series(players: number, points: number, step: number): Series {
  const from = NOW - points * step;
  const count = (_: unknown, index: number) => {
    const hour = new Date(from + index * step).getHours();
    const wave = 0.62 + 0.38 * Math.cos(((hour - 21) / 12) * Math.PI);
    return index > points * 0.3 && index < points * 0.32 ? null : Math.round(players * wave * (1 + 0.02 * Math.sin(index * 1.7)));
  };
  return { from, step, players: Array.from({ length: points }, count) };
}

export function demo(options: URLSearchParams): Engine {
  const state = options.get("state");
  const player: Player = {
    state: options.get("service") === "move" ? "unmoved" : options.has("player") ? "ready" : "missing",
    in_service: options.has("service"),
    has_chip: !options.has("nochip"),
    settings: {
      nickname: options.has("player") ? "Alex_Rivers" : "",
      language: options.get("language"),
      game_directory: null,
      layer: null,
      added_layers: [],
      clients: {},
      offered: options.has("offer") ? [] : GAMES.map(({ name }) => name),
      phrase_saved: options.has("player"),
    },
  };
  let isDownloaded = !options.has("download") || options.get("download") === "update";
  let isUpdated = false;
  let isStopped = false;
  const downloaded: Record<string, string> = {};
  let hasOldLayer = options.get("layers") === "old";
  const downloadedLayers: { program: string; name: string; note: string; is_ready: boolean }[] = [];
  let wasSearched = !options.has("search");
  const after = async <T>(value: T, delay = DELAY): Promise<T> => {
    await new Promise((resolve) => setTimeout(resolve, delay));
    return structuredClone(value);
  };
  return {
    look: async () => {
      const { default: logo } = await import("../brand/logo.svg?raw");
      const { default: fluxer } = await import("../brand/fluxer.png?inline");
      return {
        name: brand.name,
        tagline: brand.tagline,
        logo: `data:image/svg+xml;base64,${btoa(logo)}`,
        background: null,
        theme: (options.get("theme") ?? "dark") as Look["theme"],
        colors: brand.colors,
        links: brand.links.map((link) => ({ ...link, icon: "icon" in link ? fluxer : null })),
        for_owners: "https://crustline.online",
        is_configured: state !== "unconfigured",
        has_own_servers: false,
        asks_for_game: true,
        uses_layers: !options.has("plain"),
        layers: options.has("plain")
          ? []
          : [
              { name: "Example Layer", note: "NVIDIA", has_download: false, clients: null },
              { name: "Other Layer", note: "", has_download: true, clients: ["Sawgrass"] },
              { name: "Third Layer", note: "", has_download: true, clients: ["Sawgrass"] },
            ],
        clients: options.has("plain") ? [] : GAMES.map((client) => ({ name: client.name, game: client.game, has_download: "download" in client })),
        has_history: !options.has("plain"),
        starts_alone: !options.has("plain"),
      };
    },
    player: () => after(player, 0),
    openWords: async () => {
      await after(null, 2500);
      player.state = "ready";
    },
    createPlayer: async () => {
      await after(null);
      player.state = "ready";
    },
    restorePlayer: async (phrase) => {
      await after(null);
      if (phrase.trim().split(/\s+/).length !== 24) throw { code: "wrong_phrase", detail: "" } satisfies Problem;
      player.state = "ready";
      player.settings.phrase_saved = true;
    },
    phrase: () => after(PHRASE),
    changeSettings: async (settings) => {
      if (!/^[!-~]{3,24}$/.test(settings.nickname)) throw { code: "wrong_nickname", detail: "" } satisfies Problem;
      player.settings = structuredClone(settings);
    },
    servers: () => {
      // With `outside`, there are few others, so that both can be seen at once.
      const own = options.has("outside") ? SERVERS.filter(({ project }) => project === null).slice(0, 4) : SERVERS;
      const many = Array.from({ length: Number(options.get("outside") ?? 0) }, (_, index) => {
        const server = OUTSIDE[index % OUTSIDE.length]!;
        return { ...server, id: id(index + 100, "e"), name: `${server.name} ${index}`, players: Math.max(0, 90 - index) };
      });
      const list: ServerList = { servers: [...own, ...OUTSIDE, ...many], projects: PROJECTS, asked: 3, problem: null };
      if (state === "empty") [list.servers, list.projects] = [[], []];
      if (state === "offline") {
        list.servers = SERVERS.filter((server) => server.is_saved).map((server) => ({
          ...server,
          players: null,
          max_players: null,
          queue: null,
          project: null,
          hubs: 0,
        }));
        list.projects = [];
        list.asked = 0;
        list.problem = { code: "no_hub", detail: "no Hub is known or answers" };
      }
      return after(list);
    },
    setFavourite: async (id, isFavourite) => {
      const found = [...PROJECTS, ...SERVERS, ...OUTSIDE].find((one) => one.id === id);
      if (found) found.is_favourite = isFavourite;
    },
    picture: async (hash) => {
      const width = hash.endsWith(LOGO) ? 128 : 320;
      const height = hash.endsWith(LOGO) ? 128 : 120;
      const drawn = art(hash, width, height);
      drawn.setAttribute("width", `${width}`);
      drawn.setAttribute("height", `${height}`);
      drawn.setAttribute("xmlns", "http://www.w3.org/2000/svg");
      return after(`data:image/svg+xml,${encodeURIComponent(drawn.outerHTML)}`);
    },
    history: () => {
      if (state === "offline") return after(null);
      return after({
        day: series(47_000, 144, 600_000),
        week: series(47_000, 168, 3_600_000),
        connected: { day: series(9000, 144, 600_000), week: series(9000, 168, 3_600_000) },
      });
    },
    serverHistory: (ids) => {
      const players = SERVERS.filter(({ id }) => ids.includes(id)).reduce((sum, server) => sum + (server.players ?? 0), 0);
      return after(series(players, 144, 600_000));
    },
    clientIn: async (name, directory) => (options.has("wrongfolder") ? null : `${directory}\\${name}\\module.dll`),
    ping: async (id) => {
      const place = SERVERS.findIndex((server) => server.id === id);
      return after(SERVERS[place]?.players === null ? null : 38 + ((place * 17) % 60), 300);
    },
    play: async (_, __, acceptUnknown, onStage) => {
      onStage("signing_in");
      await after(null, 900);
      if (!isDownloaded) throw { code: "client_to_download", detail: "FasterMP" } satisfies Problem;
      const code = options.get("play");
      if (code && !(code === "unknown_fit" && acceptUnknown)) {
        throw { code, detail: "you are banned from this server for another 7 days: Speed hack" } satisfies Problem;
      }
      onStage("starting");
      await after(null, 900);
      onStage("running");
      await after(null, 2000);
    },
    offer: (_, client) => {
      const isArchive = client === "ReVIved-MP";
      const size = isArchive ? 199_939_066 : 47_953_408;
      return after({ name: client ?? "FasterMP", version: isArchive ? "0.1.463" : "214", site: "example.org", size, is_signed: !isArchive });
    },
    update: () => {
      const isNew = options.get("download") === "update" && !isUpdated;
      return after(isNew ? { name: "AmericasM", version: "6.4.0", site: "example.org", size: 37_974_610, is_signed: true } : null);
    },
    download: async (_, client, onProgress) => {
      const total = 47_953_408;
      isStopped = false;
      for (let part = 0; part <= 40; part++) {
        if (isStopped || (part > 20 && options.get("download") === "fails")) {
          throw { code: "download_failed", detail: "the connection was closed" } satisfies Problem;
        }
        onProgress({ done: (total * part) / 40, total });
        await after(null, 100);
      }
      [isDownloaded, isUpdated] = [true, true];
      const file = `C:\\Users\\Alex\\modules\\${client ?? "214"}\\module.dll`;
      if (client) downloaded[client] = file;
      return file;
    },
    layerOffer: (name) => after({ name, version: "0.8.1", site: "example.org", size: 227_701_264, is_signed: false }),
    downloadLayer: async (name, onProgress) => {
      const total = 227_701_264;
      isStopped = false;
      for (let part = 0; part <= 20; part++) {
        if (isStopped || (part > 10 && options.get("download") === "fails")) {
          throw { code: "download_failed", detail: "the connection was closed" } satisfies Problem;
        }
        onProgress({ done: (total * part) / 20, total });
        await after(null, 100);
      }
      const program = `C:\\Users\\Alex\\layers\\${name}\\layer.exe`;
      hasOldLayer = false;
      downloadedLayers.push({ program, name, note: "", is_ready: true });
      return program;
    },
    stopDownload: async () => {
      isStopped = true;
    },
    version: () => after({ number: "0.1.0", build: "1a2b3c4", is_release: options.has("release"), updates_itself: true }, 0),
    newLauncher: async () => {
      await after(null);
      if (options.get("launcher") === "unknown") throw { code: "update_failed", detail: "the site does not answer" } satisfies Problem;
      return options.has("launcher") ? { version: "0.2.0" } : null;
    },
    installLauncher: async (onProgress) => {
      const total = 17_298_046;
      for (let part = 0; part <= 20; part++) {
        if (part > 10 && options.get("launcher") === "fails") {
          throw { code: "update_failed", detail: "the connection was closed" } satisfies Problem;
        }
        onProgress({ done: (total * part) / 20, total });
        await after(null, 100);
      }
      // The real launcher closes here.
      await after(null, 2000);
      location.reload();
    },
    installed: async (search) => {
      wasSearched ||= search;
      const games = [
        { directory: "D:\\Game", name: "Example Game" },
        { directory: "E:\\Backup\\Game", name: "Example Game" },
      ];
      const folder = player.settings.game_directory;
      if (folder && !games.some(({ directory }) => directory === folder)) games.push({ directory: folder, name: "" });
      const found = [
        { program: "C:\\Programs\\Example\\example.exe", name: "Example Layer", note: "NVIDIA", is_ready: true },
        { program: "D:\\Other-1.2\\other.exe", name: "Other Layer", note: "", is_ready: true },
      ];
      const added = player.settings.added_layers.map((program) => ({
        program,
        name: program.split("\\").at(-1)!.replace(/\.exe$/, ""),
        note: "",
        is_ready: false,
      }));
      const layers = options.get("layers") === "none" ? [...downloadedLayers, ...added] : [...found, ...downloadedLayers, ...added];
      const chosen = player.settings.layer ?? layers[0]?.program;
      const chosenFile = (name: string) => player.settings.clients[name] ?? null;
      const files = (name: string, index: number) => {
        const isThere = !options.has("nomodule") && index < 3 && wasSearched;
        const found = isThere ? [`D:\\Games\\${name}\\module.dll`] : [];
        if (index === 0 && isThere) found.push("C:\\Users\\Alex\\Downloads\\Sawgrass\\module.dll");
        const file = chosenFile(name) ?? downloaded[name] ?? null;
        return file === null ? found : [file, ...found.filter((other) => other !== file)];
      };
      const hasGame = !options.has("nogame");
      const installed: Installed = {
        games: hasGame ? games.map((game, index) => ({ ...game, is_chosen: folder ? game.directory === folder : index === 0 })) : [],
        layers: !options.has("plain") ? layers.map((layer) => ({ ...layer, is_chosen: layer.program === chosen })) : [],
        layer_updates: hasOldLayer ? [{ name: "Other Layer", version: "0.8.1" }] : [],
        clients: options.has("plain") ? [] : GAMES.map(({ name }, index) => ({ name, files: files(name, index), is_downloaded: files(name, index)[0]?.includes("\\modules\\") ?? false })),
        is_complete: wasSearched,
      };
      return after(installed, search ? 3000 : DELAY);
    },
    gameIn: async (directory) => ({ directory, name: "", is_chosen: true }),
    chooseProgram: async () => "D:\\Tools\\mine.exe",
    chooseDirectory: async () => "C:\\Games\\Mine",
    wantedServer: async () => {
      const wanted = options.get("server");
      options.delete("server");
      const places: Record<string, string> = { outside: OUTSIDE.at(-1)!.id, project: SERVERS[2]!.id, gone: id(1, "b") };
      return wanted === null ? null : (places[wanted] ?? wanted);
    },
    onWanted: () => {},
    openLink: async (index) => console.log(`link ${index}`),
  };
}

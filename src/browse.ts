// Which servers are shown, and in which order. No interface here, so that it
// can be tested.
import type { Project, Server } from "./engine";

export type View = "servers" | "favourites" | "recent" | "bans";

export interface Wishes {
  view: View;
  search: string;
  mode: string;
  /** What the servers announce as their game, which stands for the module. */
  game: string;
  crowd: Crowd;
  /** Code such as `en`. */
  language: string;
  /** Without those that ask for a password, which the launcher cannot enter. */
  isOpen: boolean;
  order: Order;
}

/** Those with players, those without, or both. */
export type Crowd = "" | "some" | "none";

/** As the list comes, which is by players or as the owner wants it, or by name. */
export type Order = "" | "name";

export const NO_WISHES: Wishes = {
  view: "servers",
  search: "",
  mode: "",
  game: "",
  crowd: "",
  language: "",
  isOpen: false,
  order: "",
};

/** Whether something other than the view narrows or sorts the list. */
export const isWishing = (wishes: Wishes) =>
  Object.entries(NO_WISHES).some(([key, none]) => key !== "view" && wishes[key as keyof Wishes] !== none);

/** One line of the list: a project with its servers, or a server on its own. */
export interface Entry {
  id: string;
  isProject: boolean;
  name: string;
  summary: string | null;
  mode: string | null;
  languages: string[];
  picture: string | null;
  game: string;
  /** Never empty. Those of a project begin with the fullest one. */
  servers: Server[];
  /** `null` if no Hub lists any of the servers. */
  players: number | null;
  places: number;
  /** A server without a node, which comes after all others. */
  isOutside: boolean;
  isFavourite: boolean;
  /** When the player was there last. */
  played: number | null;
}

const sum = (values: number[]) => values.reduce((total, value) => total + value, 0);

function entry(servers: Server[], project: Project | null): Entry {
  const [first] = servers as [Server];
  const { id, name, summary, mode, languages, picture, is_favourite } = project ?? first;
  const listed = servers.filter(({ players }) => players !== null);
  const visits = servers.flatMap(({ played }) => (played === null ? [] : [played]));
  return {
    id,
    isProject: project !== null,
    name,
    summary,
    mode,
    languages,
    picture,
    game: first.game,
    servers,
    players: listed.length > 0 ? sum(listed.map((server) => server.players!)) : null,
    isOutside: first.is_outside,
    places: sum(listed.map((server) => server.max_players ?? 0)),
    isFavourite: is_favourite || servers.some((server) => server.is_favourite),
    played: visits.length > 0 ? Math.max(...visits) : null,
  };
}

/**
 * Puts the servers of a project together. Entries with more players come first,
 * unless `keepOrder` says that the owner of the launcher has chosen the order.
 */
export function group(servers: Server[], projects: Project[], keepOrder = false): Entry[] {
  const known = new Map(projects.map((project) => [project.id, project]));
  const members = new Map<string, Server[]>();
  for (const server of servers) {
    // An id of a project is never the one of a server.
    const id = server.project !== null && known.has(server.project) ? server.project : server.id;
    const others = members.get(id);
    if (others) others.push(server);
    else members.set(id, [server]);
  }
  const players = (server: { players: number | null }) => server.players ?? -1;
  const entries = [...members].map(([id, servers]) => {
    const project = known.get(id) ?? null;
    if (project) servers.sort((a, b) => players(b) - players(a) || a.name.localeCompare(b.name));
    return entry(servers, project);
  });
  const last = (entry: Entry) => Number(entry.isOutside);
  // A stable sort keeps the order of the owner.
  return entries.sort((a, b) => last(a) - last(b) || (keepOrder ? 0 : players(b) - players(a)));
}

const BELONGS: Record<View, (entry: Entry) => boolean> = {
  servers: () => true,
  favourites: (entry) => entry.isFavourite,
  recent: (entry) => entry.played !== null,
  bans: (entry) => entry.servers.some((server) => server.ban !== null),
};

export const inView = (entries: Entry[], view: View) => entries.filter(BELONGS[view]);

/** Modes are written by people, so "Roleplay" and "roleplay " are one. */
const plain = (text: string | null) => (text ?? "").trim().toLocaleLowerCase();

export function browse(entries: Entry[], wishes: Wishes): Entry[] {
  const words = plain(wishes.search).split(/\s+/);
  const isFound = (entry: Entry) =>
    [entry, ...entry.servers].some(({ name, summary, mode }) => {
      const text = plain([name, summary, mode].join(" "));
      return words.every((word) => text.includes(word));
    });
  const found = inView(entries, wishes.view).filter(
    (entry) =>
      isFound(entry) &&
      (!wishes.mode || plain(entry.mode) === plain(wishes.mode)) &&
      (!wishes.game || entry.game === wishes.game) &&
      (!wishes.language || languagesOf(entry).has(wishes.language)) &&
      (!wishes.isOpen || entry.servers.some((server) => !server.is_locked)) &&
      // A server that no Hub lists at the moment has nobody on it, as far as we know.
      (!wishes.crowd || (wishes.crowd === "some") === (entry.players ?? 0) > 0),
  );
  if (wishes.order === "name") {
    // Those without a node stay below.
    const last = (entry: Entry) => Number(entry.isOutside);
    return found.sort((a, b) => last(a) - last(b) || BY_NAME.compare(sortable(a.name), sortable(b.name)));
  }
  return wishes.view === "recent" ? found.sort((a, b) => b.played! - a.played!) : found;
}

const BY_NAME = new Intl.Collator(undefined, { numeric: true });
/** Many names begin with an ornament. */
const sortable = (name: string) => name.replace(/^[^\p{L}\p{N}]+/u, "");

const languagesOf = (entry: Entry) =>
  new Set([...entry.languages, ...entry.servers.flatMap(({ languages }) => languages)]);

/** Each language with the number of entries that have it, the most common first. */
export function languages(entries: Entry[]): [string, number][] {
  const found = new Map<string, number>();
  for (const code of entries.flatMap((entry) => [...languagesOf(entry)])) found.set(code, (found.get(code) ?? 0) + 1);
  return [...found].sort(([a, one], [b, other]) => other - one || a.localeCompare(b));
}

/** The modes that most entries have. The spelling that comes first stands for the others. */
export function modes(entries: Entry[], most: number): string[] {
  const found = new Map<string, { mode: string; count: number }>();
  for (const { mode } of entries) {
    const key = plain(mode);
    if (mode === null || key === "") continue;
    const known = found.get(key);
    if (known) known.count += 1;
    else found.set(key, { mode, count: 1 });
  }
  const sorted = [...found.values()].sort((a, b) => b.count - a.count);
  return sorted.slice(0, most).map(({ mode }) => mode);
}

/** Whether a new player gets in at once. A server without numbers does not say. */
export function room(server: Server): "free" | "full" | "unknown" {
  if (server.players === null || !server.max_players) return "unknown";
  return (server.queue ?? 0) > 0 || server.players >= server.max_players ? "full" : "free";
}

/** Where a player of the project should go: among many people, but not into a queue. */
export function best(entry: Entry): Server {
  const isOpen = (server: Server) => server.ban === null && server.fit !== "no";
  const { servers } = entry;
  const free = servers.find((server) => isOpen(server) && room(server) === "free");
  return free ?? servers.find(isOpen) ?? servers[0]!;
}

import { expect, test } from "vitest";
import { best, browse, group, isWishing, languages, modes, NO_WISHES, room } from "./browse";
import type { Project, Server } from "./engine";

function server(id: string, rest: Partial<Server> = {}): Server {
  return {
    id,
    name: id,
    players: 1,
    max_players: 10,
    queue: 0,
    game: "one",
    project: null,
    hubs: 1,
    is_saved: false,
    is_outside: false,
    is_locked: false,
    languages: [],
    mode: null,
    summary: null,
    picture: null,
    is_favourite: false,
    played: null,
    ban: null,
    fit: "unknown",
    reasons: [],
    ...rest,
  };
}

test("servers with and without players", () => {
  const entries = group([server("busy"), server("empty", { players: 0 }), server("unknown", { players: null })], []);
  const names = (crowd: "" | "some" | "none") => browse(entries, { ...NO_WISHES, crowd }).map(({ id }) => id);
  expect(names("")).toEqual(["busy", "empty", "unknown"]);
  expect(names("some")).toEqual(["busy"]);
  expect(names("none")).toEqual(["empty", "unknown"]);
});

test("servers by language, without a password and by name", () => {
  const outside = { is_outside: true };
  const entries = group(
    [
      server("★ b", { languages: ["ru", "en"], players: 9 }),
      server("a", { languages: ["en"], is_locked: true }),
      server("0", { ...outside, languages: ["de"] }),
    ],
    [],
  );
  const names = (wishes: object) => browse(entries, { ...NO_WISHES, ...wishes }).map(({ id }) => id);
  expect(names({ language: "en" })).toEqual(["★ b", "a"]);
  expect(names({ isOpen: true })).toEqual(["★ b", "0"]);
  expect(names({ order: "name" })).toEqual(["a", "★ b", "0"]);
  expect(languages(entries)).toEqual([["en", 2], ["de", 1], ["ru", 1]]);
  expect(isWishing({ ...NO_WISHES, view: "recent" })).toBe(false);
  expect(isWishing({ ...NO_WISHES, order: "name" })).toBe(true);
});

const project = (id: string, rest: Partial<Project> = {}): Project => ({
  id,
  name: id,
  languages: [],
  mode: null,
  summary: null,
  picture: null,
  is_favourite: false,
  ...rest,
});

const servers = [
  server("b", { players: 9, mode: "Roleplay", played: 1 }),
  server("a", { players: 4, mode: "roleplay ", is_favourite: true, played: 2, game: "two" }),
  server("p1", { players: 3, project: "p" }),
  server("p2", { players: 7, project: "p", played: 3 }),
  server("c", { players: null, max_players: null, mode: "Racing", ban: { text: "", at: 0 } }),
];
const projects = [project("p", { mode: "Racing" }), project("empty")];
const entries = group(servers, projects);
const names = (wishes: object) =>
  browse(entries, { ...NO_WISHES, ...wishes })
    .map(({ id }) => id)
    .join("");

test("servers without a node come last in any order", () => {
  const mixed = [server("x", { players: 99, is_outside: true }), server("a", { players: 1 }), server("b", { players: 5 })];
  const ids = (keepOrder: boolean) => group(mixed, [], keepOrder).map(({ id }) => id).join("");
  expect([ids(false), ids(true)]).toEqual(["bax", "abx"]);
});

test("a project counts as one entry with all its players", () => {
  expect(names({})).toBe("pbac");
  const [first] = entries;
  expect(first).toMatchObject({ isProject: true, players: 10, places: 20, played: 3 });
  expect(first!.servers.map(({ id }) => id)).toEqual(["p2", "p1"]);
  expect(entries[1]).toMatchObject({ isProject: false, name: "b", players: 9 });
  expect(entries[3]!.players).toBe(null);
});

test("the order of the owner stays", () => {
  expect(group(servers, projects, true).map(({ id }) => id).join("")).toBe("bapc");
});

test("a project that is not confirmed or not known is not made up", () => {
  expect(group([server("a", { project: "x" })], []).map(({ id, isProject }) => [id, isProject])).toEqual([["a", false]]);
});

test("entries are found by what the player asks for", () => {
  expect(names({ search: " B" })).toBe("b");
  expect(names({ search: "P1" })).toBe("p");
  // All words, in any order, and also in the description and the mode.
  const told = group([server("Harbor", { summary: "Jobs and police", mode: "Roleplay" }), server("Bay")], []);
  const found = (search: string) => browse(told, { ...NO_WISHES, search }).map(({ id }) => id);
  expect(found("police harbor")).toEqual(["Harbor"]);
  expect(found("rolepl")).toEqual(["Harbor"]);
  expect(found("police bay")).toEqual([]);
  expect(names({ mode: "Roleplay" })).toBe("ba");
  expect(names({ game: "two" })).toBe("a");
});

test("each view has its entries", () => {
  expect(names({ view: "favourites" })).toBe("a");
  expect(names({ view: "recent" })).toBe("pab");
  expect(names({ view: "bans" })).toBe("c");
});

test("the same mode in another spelling is offered once, frequent ones first", () => {
  expect(modes(entries, 5)).toEqual(["Racing", "Roleplay"]);
  expect(modes([...entries, ...group([server("d", { mode: "ROLEPLAY" })], [])], 1)).toEqual(["Roleplay"]);
});

test("a quick start leads to people, but not into a queue or to a ban", () => {
  const full = server("full", { players: 10 });
  const queue = server("queue", { players: 9, queue: 2 });
  const banned = server("banned", { players: 8, ban: { text: "", at: 0 } });
  const free = server("free", { players: 2 });
  const of = (...members: Server[]) =>
    best(group(members.map((member) => ({ ...member, project: "p" })), projects)[0]!).id;
  expect([full, queue, free, servers[4]!].map(room)).toEqual(["full", "full", "free", "unknown"]);
  expect(of(full, queue, banned, free)).toBe("free");
  expect(of(queue, full, banned)).toBe("full");
  expect(of(banned)).toBe("banned");
});

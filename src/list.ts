// The page with the servers: how many people play, the projects and servers as
// tiles or lines, and what is chosen at the bottom.
import {
  best,
  browse,
  type Crowd,
  type Entry,
  inView,
  isWishing,
  languages,
  modes,
  NO_WISHES,
  type Order,
  room,
  type View,
} from "./browse";
import { chart, peak, spark } from "./chart";
import type { Context } from "./context";
import { problemView } from "./dialogs";
import { el } from "./dom";
import type { Series, Server, Totals } from "./engine";
import { flag, languageName } from "./flags";
import { icon } from "./icons";
import { loader } from "./loader";
import { date, number, t } from "./texts";

/** How many rows are drawn at once. More come before the player has seen them all. */
const ROWS = 12;
/** So far below the window, in pixels, the next rows are already there. */
const AHEAD = 1200;
/** Our Hubs name six for the servers without a node. */
const MAX_MODES = 7;
const MAX_FLAGS = 3;
const TILE_WIDTH = 284;
const LINE_WIDTH = 500;
const GAP = 12;
const STYLE_KEY = "list-style";

type Counted = Pick<Entry, "players" | "places">;

export class ListPage {
  readonly element: HTMLElement;
  /** Until there is a first list. */
  readonly loader = loader();
  private wishes = { ...NO_WISHES };
  /** How many rows are there now. */
  private rows = ROWS;
  private isList = localStorage.getItem(STYLE_KEY) === "list";
  private columns = 1;
  /** The entry and the server that the bar at the bottom shows. */
  private chosen: string | null = null;
  private server: string | null = null;
  private isOpen = false;
  private onlyFree = false;
  private isWeek = false;
  private totals: Totals | null = null;
  private readonly pings = new Map<string, number | null>();
  private readonly sparks = new Map<string, Series | null>();

  private readonly notice = el("div", { class: "notice" });
  private readonly head = el("div", { class: "head" });
  private readonly tools = el("div", { class: "tools" });
  private readonly choices = el("div", { class: "choices" });
  private readonly filters = el("div", { class: "filters" });
  private readonly sum = el("div", { class: "sum" });
  private readonly styles = el("div", { class: "styles" });
  private readonly bands = el("div", { class: "bands" });
  private readonly bar = el("footer", { class: "bar" });
  private readonly main: HTMLElement;

  constructor(private readonly context: Context) {
    const search = el("input", {
      type: "search",
      placeholder: t("search"),
      "aria-label": t("search"),
      oninput: () => {
        this.wishes.search = search.value;
        this.rows = ROWS;
        this.drawList();
      },
    });
    this.tools.append(search, this.choices, this.sum, this.styles, this.filters);
    this.main = el("main", { class: "list" }, this.notice, this.head, this.tools, this.bands);
    this.element = el("div", { class: "list-page" }, this.main, this.bar);
    this.main.addEventListener("scroll", () => this.extend(), { passive: true });
    new ResizeObserver(() => {
      this.fit();
      this.extend();
    }).observe(this.main);
    this.draw();
  }

  /** The view is chosen in the row at the top. */
  show(view: View) {
    this.wishes.view = view;
    this.rows = ROWS;
    this.isOpen = false;
    this.main.scrollTop = 0;
    this.draw();
  }

  /** Shows this server, whatever the player has looked for before. */
  choose(server: string) {
    const entry = this.entries.find(({ servers }) => servers.some(({ id }) => id === server));
    if (!entry) return;
    this.wishes = { ...NO_WISHES };
    this.tools.querySelector("input")!.value = "";
    const row = this.allRows().findIndex((row) => row.includes(entry));
    this.rows = Math.max(ROWS, row + 1);
    this.draw();
    this.open(entry, entry.isProject);
    this.server = server;
    this.drawBands();
    this.bands.querySelector(".entry.on")?.scrollIntoView({ block: "nearest" });
  }

  get view(): View {
    return this.wishes.view;
  }

  /** After a new list. */
  update() {
    // The numbers and distances are from before.
    this.pings.clear();
    this.sparks.clear();
    this.draw();
    if (!this.context.look.has_history) return;
    const read = this.context.engine.history().catch(() => null);
    void read.then((totals) => {
      this.totals = totals;
      this.drawHead();
    });
  }

  draw() {
    this.drawNotice();
    this.drawHead();
    this.drawList();
  }

  private get entries(): Entry[] {
    return this.context.entries;
  }

  /** What the player should know before the servers. */
  drawNotice() {
    const { player, list, newer } = this.context;
    const isAtRisk = player.state === "ready" && !player.settings.phrase_saved;
    const reminder = el(
      "div",
      { class: "reminder" },
      el("p", {}, t("phrase.reminder")),
      el("button", { type: "button", onclick: () => void this.context.showPhrase() }, t("phrase.show")),
    );
    this.notice.replaceChildren(
      ...(newer.update ? [this.newVersion(newer.update.version)] : []),
      ...(list?.problem ? [problemView(list.problem)] : []),
      ...(isAtRisk ? [reminder] : []),
    );
  }

  private newVersion(version: string): HTMLElement {
    return el(
      "section",
      { class: "new-version", "aria-label": t("launcher_update.title") },
      icon("download"),
      el(
        "div",
        {},
        el("h2", {}, t("launcher_update.title")),
        el("p", {}, t("launcher_update.text", { version })),
      ),
      el(
        "button",
        { type: "button", class: "large primary", onclick: () => this.context.showUpdate() },
        t("launcher_update"),
      ),
    );
  }

  private drawHead() {
    const { totals } = this;
    const { lang } = document.documentElement;
    const { look } = this.context;
    const { entries } = this;
    const sum = (some: Entry[]) => some.reduce((sum, { players }) => sum + (players ?? 0), 0);
    const connected = entries.filter(({ isOutside }) => !isOutside);
    const hasOthers = connected.length < entries.length;
    const listed = entries.flatMap(({ servers }) => servers).filter(({ players }) => players !== null).length;
    const fact = (name: string, count: number) => el("span", {}, name, " ", el("strong", {}, number(count)));
    const numbers = el(
      "div",
      { class: "online" },
      el("h1", {}, t("online")),
      el("strong", { class: "total" }, this.context.list ? number(sum(entries)) : "–"),
      el(
        "div",
        { class: "facts" },
        ...(hasOthers ? [el("span", { class: "part" }, look.name, " ", el("strong", {}, number(sum(connected))))] : []),
        fact(t("projects"), entries.filter(({ isProject }) => isProject).length),
        fact(t("view.servers"), listed),
      ),
    );
    const tagline = look.tagline[lang] ?? look.tagline["en"];
    this.head.replaceChildren(
      numbers,
      totals ? this.history(totals) : el("p", { class: "tagline" }, tagline ?? ""),
    );
  }

  private history(totals: Totals): HTMLElement {
    const series = this.isWeek ? totals.week : totals.day;
    const connected = this.isWeek ? totals.connected?.week : totals.connected?.day;
    const hasOthers = this.entries.some(({ isOutside }) => isOutside);
    const part = connected && hasOthers ? { name: this.context.look.name, series: connected } : null;
    const text = t("peak", { count: number(peak(series)) });
    const told = el("span", { class: "told" }, text);
    const choose = (isWeek: boolean) => () => {
      this.isWeek = isWeek;
      this.drawHead();
    };
    return el(
      "div",
      { class: "chart-box" },
      el(
        "div",
        { class: "chart-head" },
        told,
        this.chip(t("day"), !this.isWeek, choose(false)),
        this.chip(t("week"), this.isWeek, choose(true)),
      ),
      chart(series, part, (point) => {
        told.textContent = point ?? text;
      }),
    );
  }

  private chip(text: string, isOn: boolean, onclick: () => void, label: string | null = null): HTMLElement {
    return el(
      "button",
      { type: "button", class: isOn ? "chip on" : "chip", "aria-pressed": String(isOn), "aria-label": label, onclick },
      text,
    );
  }

  private drawTools(count: number) {
    const { wishes } = this;
    const { look } = this.context;
    // Whoever offers a few own servers needs nothing to choose from them.
    this.tools.hidden = look.has_own_servers;
    const search = (change: () => void) => () => {
      change();
      this.rows = ROWS;
      this.drawList();
    };
    const known = modes(inView(this.entries, wishes.view), MAX_MODES);
    if (wishes.mode && !known.includes(wishes.mode)) known.push(wishes.mode);
    const select = (label: string, chosen: string, options: [string, string][], set: (value: string) => void) => {
      const list: HTMLSelectElement = el(
        "select",
        {
          "aria-label": label,
          class: chosen ? "on" : "",
          onchange: () => {
            set(list.value);
            list.className = list.value ? "on" : "";
            search(() => {})();
          },
        },
        ...options.map(([value, text]) => el("option", { value, selected: value === chosen }, text)),
      );
      return list;
    };
    const shown = inView(this.entries, wishes.view);
    const spoken = languages(shown);
    // The language that is chosen stays, even if its last server has gone.
    if (wishes.language && !spoken.some(([code]) => code === wishes.language)) spoken.push([wishes.language, 0]);
    const games = look.clients.map(({ name, game }): [string, string] => [game, name]);
    const tongues = spoken.map(([code, count]): [string, string] => [code, `${languageName(code)} (${number(count)})`]);
    const crowds: [Crowd, string][] = [["", t("crowd.all")], ["some", t("crowd.some")], ["none", t("crowd.none")]];
    const orders: [Order, string][] = [["", t("order.players")], ["name", t("order.name")]];
    const hasLocked = shown.some(({ servers }) => servers.some((server) => server.is_locked));
    // An open list of the system would close.
    if (!(document.activeElement instanceof HTMLSelectElement && this.choices.contains(document.activeElement))) {
      this.choices.replaceChildren(
        ...(games.length > 1
          ? [select(t("module"), wishes.game, [["", t("module.all")], ...games], (value) => (wishes.game = value))]
          : []),
        ...(tongues.length > 1
          ? [
              select(t("language.all"), wishes.language, [["", t("language.all")], ...tongues], (value) => {
                wishes.language = value;
              }),
            ]
          : []),
        select(t("players"), wishes.crowd, crowds, (value) => (wishes.crowd = value as Crowd)),
        select(t("order"), wishes.order, orders, (value) => (wishes.order = value as Order)),
      );
    }
    this.filters.replaceChildren(
      ...(known.length > 1
        ? ["", ...known].map((mode) =>
            this.chip(mode || t("all"), wishes.mode === mode, search(() => (wishes.mode = mode))),
          )
        : []),
      ...(hasLocked || wishes.isOpen
        ? [this.chip(t("locked.without"), wishes.isOpen, search(() => (wishes.isOpen = !wishes.isOpen)))]
        : []),
      ...(isWishing(wishes)
        ? [el("button", { type: "button", class: "chip reset", onclick: () => this.reset() }, t("reset"))]
        : []),
    );
    this.sum.textContent = count > 0 ? t("found", { count: number(count) }) : "";
    const style = (isList: boolean) => () => {
      this.isList = isList;
      localStorage.setItem(STYLE_KEY, isList ? "list" : "tiles");
      this.fit();
      this.drawList();
    };
    this.styles.replaceChildren(
      this.chip(t("tiles"), !this.isList, style(false)),
      this.chip(t("lines"), this.isList, style(true)),
    );
  }

  /** As many columns as there is room for. */
  private fit() {
    const width = this.bands.clientWidth;
    const wanted = this.isList ? LINE_WIDTH : TILE_WIDTH;
    const most = this.isList ? 2 : 5;
    const columns = Math.max(1, Math.min(most, Math.floor((width + GAP) / (wanted + GAP))));
    if (columns === this.columns) return;
    this.columns = columns;
    this.drawBands();
  }

  private get found(): Entry[] {
    return browse(this.entries, this.wishes);
  }

  private drawList() {
    const { found } = this;
    const chosen = found.find(({ id }) => id === this.chosen);
    if (!chosen) {
      this.isOpen = false;
      this.chosen = found[0]?.id ?? null;
      this.server = null;
    }
    this.drawTools(found.length);
    this.drawBands();
  }

  private get entry(): Entry | null {
    return this.entries.find(({ id }) => id === this.chosen) ?? null;
  }

  private drawBands() {
    const { found, bands } = this;
    // The new button takes the place of the one that was pressed.
    const active = document.activeElement;
    const key = active instanceof HTMLElement && bands.contains(active) ? active.dataset["key"] : undefined;
    bands.classList.toggle("lines", this.isList);
    bands.style.setProperty("--columns", String(this.columns));
    if (found.length === 0) {
      bands.replaceChildren(this.empty());
    } else {
      bands.replaceChildren(...this.drawRows(0, this.rows));
    }
    if (key !== undefined) bands.querySelector<HTMLElement>(`[data-key="${CSS.escape(key)}"]`)?.focus({ preventScroll: true });
    this.extend();
    this.drawBar();
  }

  private allRows(): Entry[][] {
    const { found, columns } = this;
    const first = found.findIndex(({ isOutside }) => isOutside);
    const end = first < 0 ? found.length : first;
    const rows: Entry[][] = [];
    for (let start = 0; start < found.length; ) {
      // The second section begins with a row of its own.
      const stop = Math.min(start + columns, start < end ? end : found.length);
      rows.push(found.slice(start, stop));
      start = stop;
    }
    return rows;
  }

  private drawRows(from: number, to: number): HTMLElement[] {
    const all = this.allRows();
    return all.slice(from, to).flatMap((row, index) => {
      const isFirst = row[0]!.isOutside && !all[from + index - 1]?.[0]?.isOutside;
      const open = row.findIndex((entry) => this.isOpen && entry.id === this.chosen);
      return [
        ...(isFirst ? [this.outsideHead()] : []),
        el("div", { class: "band" }, ...row.map((entry) => this.tile(entry))),
        ...(open >= 0 ? [this.panel(row[open]!, open)] : []),
      ];
    });
  }

  /** Adds rows until there are enough below the window. */
  private extend() {
    const { main, bands } = this;
    const { length } = this.allRows();
    // Without a height, the list is not shown.
    while (main.clientHeight > 0 && this.rows < length) {
      if (main.scrollHeight - main.scrollTop - main.clientHeight > AHEAD) return;
      const from = this.rows;
      this.rows += ROWS;
      bands.append(...this.drawRows(from, this.rows));
    }
  }

  private reset() {
    this.wishes = { ...NO_WISHES, view: this.view };
    this.tools.querySelector("input")!.value = "";
    this.rows = ROWS;
    this.choices.replaceChildren();
    this.drawList();
  }

  private outsideHead(): HTMLElement {
    return el("div", { class: "outside-head" }, el("h2", {}, t("outside")), el("p", {}, t("outside.text")));
  }

  private empty(): HTMLElement {
    const { list } = this.context;
    if (!list) {
      return el("div", { class: "empty loading" }, this.loader?.element ?? null, el("p", { role: "status" }, t("loading")));
    }
    const { view } = this.wishes;
    const hasOthers = browse(this.entries, { ...NO_WISHES, view }).length > 0;
    return el(
      "div",
      { class: "empty" },
      // The problem above the list already says why it is empty.
      (hasOthers || list.problem === null || view !== "servers") &&
        el("p", {}, t(hasOthers ? "none_found" : `none.${view}`)),
      hasOthers && el("button", { type: "button", onclick: () => this.reset() }, t("show_all")),
    );
  }

  private flags(languages: string[]): HTMLElement {
    return el("span", { class: "flags" }, ...languages.slice(0, MAX_FLAGS).map(flag));
  }

  private count({ players, places }: Counted): HTMLElement {
    // A server that does not tell its size has said nothing about players.
    if (players === null || places === 0) return el("span", { class: "count" }, "–");
    const label = `${t("players")}: ${number(players)} / ${number(places)}`;
    return el(
      "span",
      { class: "count", role: "img", "aria-label": label },
      el("strong", {}, number(players)),
      el("i", {}, " / "),
      number(places),
    );
  }

  private fill({ players, places }: Counted): HTMLElement {
    const bar = el("span", { class: "fill", "aria-hidden": "true" }, el("span"));
    const part = places > 0 ? Math.min(1, (players ?? 0) / places) : 0;
    (bar.firstElementChild as HTMLElement).style.width = `${part * 100}%`;
    return bar;
  }

  /** "Room", "No room" or the queue. */
  private roomText(server: Server): { text: string; isBusy: boolean } {
    const queue = server.queue ?? 0;
    if (server.ban) return { text: t("tag.banned"), isBusy: true };
    if (server.fit === "no") return { text: t("tag.does_not_fit"), isBusy: true };
    if (server.is_locked) return { text: t("locked"), isBusy: true };
    if (server.is_outside && room(server) === "free") return { text: t("outside.entry"), isBusy: false };
    if (server.players === null) return { text: t("not_listed"), isBusy: false };
    if (queue > 0) return { text: t("room.queue", { count: number(queue) }), isBusy: true };
    const texts = { free: t("room.free"), full: t("room.full"), unknown: "" };
    return { text: texts[room(server)], isBusy: room(server) === "full" };
  }

  /** Projects say how many servers they have, and servers whether there is room. */
  private state(entry: Entry): HTMLElement {
    if (entry.isProject) {
      const isOpen = this.isOpen && entry.id === this.chosen;
      const text = t("servers_count", { count: number(entry.servers.length) });
      return el("span", { class: "state" }, text, icon(isOpen ? "up" : "down"));
    }
    const { text, isBusy } = this.roomText(entry.servers[0]!);
    return el("span", { class: isBusy ? "state busy" : "state" }, text);
  }

  private tile(entry: Entry): HTMLElement {
    const { installation, pictures } = this.context;
    const client = installation.clientFor(entry.game);
    const missing = installation.missing(entry.game);
    const kind = [
      entry.mode,
      client && el("span", { class: missing ? "busy" : "" }, missing ? t("module.none", { name: missing }) : client.name),
    ].filter((part) => part !== null && part !== "");
    const isChosen = entry.id === this.chosen;
    const parts = {
      name: el("span", { class: "name" }, entry.name),
      kind: el("span", { class: "kind" }, ...kind.flatMap((part, index) => (index > 0 ? [" · ", part] : [part]))),
      count: this.count(entry),
      fill: this.fill(entry),
      flags: this.flags(entry.languages),
      picture: pictures.show(entry),
      state: this.state(entry),
    };
    return el(
      "button",
      {
        type: "button",
        class: `entry${isChosen ? " on" : ""}${entry.isOutside ? " outside" : ""}`,
        "data-key": entry.id,
        "aria-pressed": entry.isProject ? null : String(isChosen),
        "aria-expanded": entry.isProject ? String(isChosen && this.isOpen) : null,
        onclick: () => this.press(entry),
      },
      ...(this.isList
        ? [
            parts.picture,
            el("span", { class: "about" }, parts.name, parts.kind),
            parts.flags,
            parts.state,
            el("span", { class: "size" }, parts.count, parts.fill),
          ]
        : [
            parts.picture,
            parts.flags,
            parts.fill,
            el(
              "span",
              { class: "about" },
              el("span", { class: "pair" }, parts.name, parts.count),
              el("span", { class: "summary", title: entry.summary }, entry.summary ?? ""),
              el("span", { class: "pair" }, parts.kind, parts.state),
            ),
          ]),
    );
  }

  private press(entry: Entry) {
    const wasOpen = this.isOpen && entry.id === this.chosen;
    this.open(entry, entry.isProject && !wasOpen);
  }

  private open(entry: Entry, isOpen: boolean) {
    this.chosen = entry.id;
    this.server = null;
    this.isOpen = isOpen;
    this.onlyFree = false;
    this.drawBands();
    if (!isOpen) return;
    const [tile, area] = [this.bands.querySelector(".entry.on"), this.main];
    // The row with the filters stays at the top.
    const above = this.tools.offsetHeight + GAP;
    if (tile) area.scrollTop += tile.getBoundingClientRect().top - area.getBoundingClientRect().top - above;
  }

  /** The servers of a project, below the row with its tile. */
  private panel(entry: Entry, column: number): HTMLElement {
    const only = (onlyFree: boolean) => () => {
      this.onlyFree = onlyFree;
      this.drawBands();
    };
    const servers = entry.servers.filter((server) => !this.onlyFree || room(server) === "free");
    const chosen = this.current(entry).id;
    const panel = el(
      "section",
      { class: "panel", "aria-label": entry.name },
      el(
        "div",
        { class: "panel-head" },
        el("h2", {}, entry.name),
        this.flags(entry.languages),
        el("span", {}, entry.summary ?? ""),
        el("span", { class: "muted" }, t("servers_count", { count: number(entry.servers.length) })),
        this.chip(t("all"), !this.onlyFree, only(false)),
        this.chip(t("room.free"), this.onlyFree, only(true)),
        el("button", { type: "button", class: "chip fold", onclick: () => this.open(entry, false) }, t("fold")),
      ),
      servers.length > 0
        ? el("div", { class: "members" }, ...servers.map((server) => this.member(entry, server, server.id === chosen)))
        : el("p", { class: "empty" }, t("room.none")),
    );
    panel.style.setProperty("--notch", `${((column + 0.5) / this.columns) * 100}%`);
    return panel;
  }

  private member(entry: Entry, server: Server, isChosen: boolean): HTMLElement {
    const { text, isBusy } = this.roomText(server);
    const choose = () => {
      this.server = server.id;
      this.drawBands();
    };
    return el(
      "button",
      { type: "button", class: isChosen ? "member on" : "member", "data-key": server.id, "aria-pressed": String(isChosen), onclick: choose },
      this.context.pictures.show({ name: server.name, picture: server.picture ?? entry.picture }),
      this.flags(server.languages.slice(0, 1)),
      el(
        "span",
        { class: "about" },
        el("span", { class: "pair" }, el("span", { class: "name" }, server.name), this.count({ players: server.players, places: server.max_players ?? 0 })),
        el("span", { class: "pair" }, el("span", { class: "summary" }, server.summary ?? ""), el("span", { class: isBusy ? "state busy" : "state" }, text)),
      ),
    );
  }

  /** The server that the player has chosen, or the best one. */
  private current(entry: Entry): Server {
    return entry.servers.find(({ id }) => id === this.server) ?? best(entry);
  }

  private drawBar() {
    const { entry } = this;
    this.bar.hidden = entry === null;
    if (!entry) return;
    const server = this.current(entry);
    // While its servers are folded, the bar is about the whole project.
    const isWhole = entry.isProject && !this.isOpen;
    const shown = isWhole ? entry : { ...server, places: server.max_players ?? 0, picture: server.picture ?? entry.picture };
    const { text, isWarning } = this.about(entry, server);
    const favourite = t(entry.isFavourite ? "favourite.remove" : "favourite.add");
    const ping = el("span", { class: "ping" }, this.pingText(server.id));
    const small = el("div", { class: "spark" });
    // Nobody measures these for a server without a node.
    ping.hidden = small.hidden = server.is_outside;
    this.bar.replaceChildren(
      this.context.pictures.show(shown),
      el(
        "div",
        { class: "about" },
        el(
          "div",
          { class: "title" },
          el("h2", {}, shown.name),
          this.flags(shown.languages),
          el(
            "button",
            {
              type: "button",
              class: "star",
              title: favourite,
              "aria-label": favourite,
              "aria-pressed": String(entry.isFavourite),
              onclick: () => void this.toggleFavourite(entry),
            },
            icon("star"),
          ),
        ),
        el("p", { class: isWarning ? "busy" : "" }, text),
      ),
      small,
      el("div", { class: "size" }, this.count(shown), ping),
      el("div", { class: "actions" }, ...this.actions(entry, server, isWhole)),
    );
    if (server.is_outside) return;
    void this.measure(server.id, ping);
    void this.drawSpark(isWhole ? entry.servers.map(({ id }) => id) : [server.id], small);
  }

  /** What the player should know first. */
  private about(entry: Entry, server: Server): { text: string; isWarning: boolean } {
    const { player, installation } = this.context;
    const missing = installation.missing(entry.game);
    const warning = (text: string) => ({ text, isWarning: true });
    if (server.ban) return warning(`${t("ban.yes", { date: date(server.ban.at) })}. ${server.ban.text}`);
    if (server.fit === "no") return warning([t("fit.no"), ...server.reasons].join(". "));
    if (!player.has_chip) return warning(`${t("chip.missing")}. ${t("chip.missing_text")}`);
    if (missing) return warning(t("client.missing", { name: missing }));
    if (server.is_locked) return warning(t("locked.text"));
    if (server.is_outside) return { text: t("outside.warning"), isWarning: false };
    const isListed = server.players !== null;
    const text = server.summary ?? entry.summary ?? entry.mode ?? "";
    return { text: isListed ? text : t("not_listed"), isWarning: false };
  }

  private actions(entry: Entry, server: Server, isWhole: boolean): HTMLElement[] {
    const { player, installation, pictures } = this.context;
    const button = (text: string, look: string, onclick: () => void, disabled = false) =>
      el("button", { type: "button", class: `large ${look}`, disabled, onclick }, text);
    if (installation.missing(entry.game)) return [button(t("fix.modules_find"), "primary", () => this.context.go("modules"))];
    const canPlay = server.fit !== "no" && player.state === "ready" && player.has_chip;
    const play = () =>
      this.context.play({
        id: server.id,
        name: server.name,
        client: null,
        picture: pictures.show({ name: server.name, picture: server.picture ?? entry.picture }),
      });
    if (isWhole) {
      return [
        button(t("quick"), "outline", play, !canPlay),
        button(t("view.servers"), "primary", () => this.open(entry, true)),
      ];
    }
    const isFull = room(server) === "full";
    if (server.is_outside) {
      return [
        button(t("outside.mine"), "outline", () => void this.context.engine.openLink(null)),
        button(t("join"), "primary", play, !canPlay || isFull || server.is_locked),
      ];
    }
    return [button(t(isFull ? "join_queue" : "join"), "primary", play, !canPlay)];
  }

  private pingText(id: string): string {
    const ping = this.pings.get(id);
    return ping === undefined || ping === null ? "–" : t("ms", { ms: ping });
  }

  private async measure(id: string, place: HTMLElement) {
    if (this.pings.has(id)) return;
    const ping = await this.context.engine.ping(id).catch(() => null);
    this.pings.set(id, ping);
    place.textContent = this.pingText(id);
  }

  private async drawSpark(ids: string[], place: HTMLElement) {
    if (!this.context.look.has_history) return;
    const key = ids.join();
    let series = this.sparks.get(key);
    if (series === undefined) {
      series = await this.context.engine.serverHistory(ids).catch(() => null);
      this.sparks.set(key, series);
    }
    if (series && peak(series) > 0) place.replaceChildren(spark(series));
  }

  private async toggleFavourite(entry: Entry) {
    const { engine } = this.context;
    if (entry.isFavourite) {
      // The project can be there because of one of its servers.
      const liked = entry.servers.filter((server) => server.is_favourite).map(({ id }) => id);
      for (const id of new Set([entry.id, ...liked])) await engine.setFavourite(id, false);
    } else {
      await engine.setFavourite(entry.id, true);
    }
    await this.context.refresh();
  }
}

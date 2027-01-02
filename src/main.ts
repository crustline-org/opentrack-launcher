import "@fontsource-variable/manrope";
import { group, type Entry, type View } from "./browse";
import type { Context, Newer, Page } from "./context";
import { type Goal, goneDialog, launcherDialog, offerDialog, playDialog, problemView, showPhrase } from "./dialogs";
import { el } from "./dom";
import type { Engine, Look, Player, ServerList, Settings, Version } from "./engine";
import { connect, toProblem, windowControls } from "./engine";
import { icon, type Icon } from "./icons";
import { Installation } from "./installed";
import { ListPage } from "./list";
import { chooseLogo } from "./loader";
import { ModulesPage } from "./modules";
import { Pictures } from "./pictures";
import { SettingsPage } from "./settings";
import { chooseLanguage, t } from "./texts";
import { welcome } from "./welcome";

/** As often as the list in the game. */
const REFRESH_MS = 30_000;
const UPDATE_MS = 4 * 3_600_000;
const VIEWS: View[] = ["servers", "favourites", "recent", "bans"];

const app = document.querySelector<HTMLElement>("#app")!;

function applyBrand(look: Look) {
  document.title = look.name;
  const { style, dataset } = document.documentElement;
  dataset.theme = look.theme;
  chooseLogo(look.logo);
  for (const [name, color] of Object.entries(look.colors)) style.setProperty(`--${name}`, color);
  if (look.background) style.setProperty("--picture", `url("${look.background}")`);
}

/** The name, what `middle` brings, and the buttons that a window has. */
function titleBar(name: string, version: string, logo: string | null, ...middle: HTMLElement[]): HTMLElement {
  const control = (action: keyof typeof windowControls, name: Icon) =>
    el("button", { "aria-label": t(`window.${action}`), onclick: () => void windowControls[action]() }, icon(name));
  return el(
    "header",
    { class: "title-bar", "data-tauri-drag-region": true },
    el(
      "div",
      { class: "brand", "data-tauri-drag-region": true },
      logo !== null && el("img", { src: logo, alt: "", "data-tauri-drag-region": true }),
      el(
        "div",
        { "data-tauri-drag-region": true },
        el("strong", { "data-tauri-drag-region": true }, name),
        version !== "" && el("small", { "data-tauri-drag-region": true }, version),
      ),
    ),
    ...middle,
    el(
      "div",
      { class: "controls" },
      control("minimize", "minimize"),
      control("maximize", "maximize"),
      control("close", "cross"),
    ),
  );
}

/** The window: the row at the top and one page below it. */
class Launcher implements Context {
  list: ServerList | null = null;
  entries: Entry[] = [];
  readonly installation: Installation;
  readonly pictures: Pictures;
  private page: Page = "servers";
  private view: View = "servers";
  /** Kept while other pages are shown, so that the search is still there. */
  private servers!: ListPage;
  private shown!: ListPage | ModulesPage | SettingsPage;
  private isLoading = false;
  /** A site wants to show this server. Kept until there is a list and a player. */
  private wanted: string | null = null;
  readonly newer: Newer = { isLooking: false, hasFailed: false, at: null, update: null };
  /** The version that the player was asked about since the start. */
  private askedAbout = "";
  private top = titleBar("", "", null);
  private readonly body = el("div", { class: "body" });

  constructor(
    readonly engine: Engine,
    readonly look: Look,
    readonly version: Version,
    public player: Player,
  ) {
    this.installation = new Installation(engine, look);
    this.pictures = new Pictures(engine);
  }

  /** The keys that would load the whole page again only bring a new list. */
  private onKey(event: KeyboardEvent) {
    const isReload = event.key === "F5" || ((event.ctrlKey || event.metaKey) && event.code === "KeyR");
    if (!isReload) return;
    event.preventDefault();
    if (!event.repeat && this.look.is_configured) void this.refresh();
  }

  async start() {
    addEventListener("keydown", (event) => this.onKey(event));
    this.setLanguage();
    app.replaceChildren(this.top, this.body);
    this.drawTop(false);
    if (!this.look.is_configured) {
      this.body.replaceChildren(el("main", { class: "page" }, problemView({ code: "not_configured", detail: "" })));
      return;
    }
    this.engine.onWanted(() => void this.takeWanted());
    void this.takeWanted();
    void this.installation.start();
    void this.refresh();
    const refreshIfSeen = () => {
      if (!document.hidden) void this.refresh();
    };
    setInterval(refreshIfSeen, REFRESH_MS);
    // The list is old if the window was minimized.
    document.addEventListener("visibilitychange", refreshIfSeen);
    void this.lookForUpdate();
    setInterval(() => void this.lookForUpdate(), UPDATE_MS);
    await this.open();
  }

  /** Shows the pages, or first what is needed to have a player. */
  private async open(): Promise<void> {
    const { state, in_service, settings } = this.player;
    // The service can have a player of another launcher, and this one no name.
    const isNamed = settings.nickname !== "" || !in_service;
    if (state !== "ready" || !isNamed) {
      this.drawTop(false);
      await welcome(this.engine, this.look, this.player, this.installation, this.body);
      this.player = await this.engine.player();
      return this.open();
    }
    this.installation.onChange = () => {
      // The page with the servers says which modules are missing.
      this.servers.draw();
      if (this.shown !== this.servers) this.shown.draw();
      this.offerMissing();
    };
    this.build();
    this.showWanted();
    this.offerUpdate();
    this.offerMissing();
  }

  private async takeWanted() {
    this.wanted = (await this.engine.wantedServer()) ?? this.wanted;
    this.showWanted();
  }

  /**
   * The player still presses the button, because any site can open the launcher.
   * The server can be newer than the list, unless that `isFresh`.
   */
  private showWanted(isFresh = false) {
    const { wanted, list } = this;
    if (wanted === null || !list || !this.servers) return;
    const isThere = list.servers.some(({ id }) => id === wanted);
    if (!isThere && !isFresh) return void this.refresh();
    // Perhaps the next list has it.
    if (!isThere && list.problem) return;
    this.wanted = null;
    this.showView("servers");
    if (isThere) this.servers.choose(wanted);
    else goneDialog();
  }

  async lookForUpdate() {
    const { newer } = this;
    if (newer.isLooking || !this.version.updates_itself) return;
    newer.isLooking = true;
    this.drawVersion();
    try {
      newer.update = await this.engine.newLauncher();
      newer.at = new Date();
      newer.hasFailed = false;
    } catch {
      // The launcher works as before, and asks again later.
      newer.hasFailed = true;
    }
    newer.isLooking = false;
    this.drawVersion();
    this.servers?.drawNotice();
    if (newer.update === null || !this.servers) return;
    this.drawTop(true);
    this.offerUpdate();
  }

  private drawVersion() {
    if (this.shown instanceof SettingsPage) this.shown.drawVersion();
  }

  /** Once after each start. The button at the top and the page with the servers still say it. */
  private offerUpdate() {
    const { update } = this.newer;
    if (update === null || update.version === this.askedAbout || document.querySelector(".overlay")) return;
    this.askedAbout = update.version;
    this.showUpdate();
  }

  showUpdate() {
    if (this.newer.update) launcherDialog(this.engine, this.newer.update);
  }

  /** Once for each layer and module, as soon as the disks were looked through. */
  private offerMissing() {
    const { offered } = this.player.settings;
    const layers = this.installation.layersToDownload();
    // Without any layer, no game starts.
    if (this.installation.layer === null && !layers.every((name) => offered.includes(name)) && !document.querySelector(".overlay")) {
      return this.offerLayers();
    }
    const updates = this.installation.found.layer_updates.map(({ name, version }) => `${name} ${version}`);
    if (!updates.every((update) => offered.includes(update)) && !document.querySelector(".overlay")) return this.offerLayerUpdates();
    const names = this.installation.toDownload();
    if (names.every((name) => offered.includes(name)) || document.querySelector(".overlay")) return;
    this.offer(names);
  }

  offer(names: string[]) {
    offerDialog(this.engine, this.look, "modules", names, () => {
      const { offered } = this.player.settings;
      void this.change({ offered: [...new Set([...offered, ...names])] });
    });
  }

  offerLayers() {
    const names = this.installation.layersToDownload();
    offerDialog(this.engine, this.look, "layers", names, ([program]) => {
      const { offered } = this.player.settings;
      // A layer that works stays the chosen one.
      const choice = program !== undefined && this.installation.layer === null ? { layer: program } : {};
      void this.change({ offered: [...new Set([...offered, ...names])], ...choice });
    });
  }

  offerLayerUpdates() {
    const updates = this.installation.found.layer_updates;
    const names = updates.map(({ name }) => name);
    // The engine puts the new version in the place of the old one.
    offerDialog(this.engine, this.look, "layer_updates", names, () => {
      const { offered } = this.player.settings;
      void this.change({ offered: [...new Set([...offered, ...updates.map(({ name, version }) => `${name} ${version}`)])] });
    });
  }

  /** Makes the pages, also again for another language. */
  private build() {
    this.servers = new ListPage(this);
    if (this.list) this.servers.update();
    this.show();
  }

  private show() {
    const { page } = this;
    this.shown = page === "servers" ? this.servers : page === "modules" ? new ModulesPage(this) : new SettingsPage(this);
    this.drawTop(true);
    this.body.replaceChildren(this.shown.element);
  }

  private setLanguage() {
    document.documentElement.lang = chooseLanguage(this.player.settings.language, navigator.languages);
  }

  private drawTop(hasMenu: boolean) {
    const { look, player } = this;
    const { nickname } = player.settings;
    const item = (text: string, isCurrent: boolean, onclick: () => void) =>
      el("button", { class: "item", "aria-current": isCurrent && "page", onclick }, text);
    const views = VIEWS.map((view) =>
      item(t(`view.${view}`), this.page === "servers" && this.view === view, () => this.showView(view)),
    );
    const menu = el(
      "nav",
      { "data-tauri-drag-region": true },
      ...views,
      look.clients.length > 0 && item(t("modules.short"), this.page === "modules", () => this.go("modules")),
      item(t("settings"), this.page === "settings", () => this.go("settings")),
    );
    const renew =
      this.newer.update !== null &&
      el("button", { class: "primary renew", onclick: () => this.showUpdate() }, t("launcher_update"));
    const { number, build, is_release } = this.version;
    // Trial builds have the number of a release.
    const version = is_release || build === "" ? number : `${number} · ${build}`;
    const me = el(
      "button",
      { class: "me", title: nickname, onclick: () => this.go("settings") },
      el("span", { class: "avatar", "aria-hidden": "true" }, (nickname[0] ?? "?").toLocaleUpperCase()),
      el("span", {}, nickname),
    );
    const contacts = look.links.flatMap(({ label, icon }, index) =>
      icon === null
        ? []
        : [
            el(
              "button",
              { class: "contact", title: label, "aria-label": label, onclick: () => void this.engine.openLink(index) },
              el("img", { src: icon, alt: "" }),
            ),
          ],
    );
    const top = titleBar(look.name, version, look.logo, ...(hasMenu ? [menu, ...(renew ? [renew] : []), ...contacts, me] : contacts));
    this.top.replaceWith(top);
    this.top = top;
  }

  private showView(view: View) {
    this.view = view;
    this.page = "servers";
    this.servers.show(view);
    this.show();
  }

  go(page: Page) {
    this.page = page;
    this.show();
  }

  play(goal: Goal) {
    if (this.player.state !== "ready" || !this.player.has_chip) return;
    const fix = (page: Page) => this.go(page === "modules" && this.look.clients.length === 0 ? "settings" : page);
    const onPlayed = () => {
      void this.refresh();
      // A module may have been downloaded.
      void this.installation.reload();
    };
    playDialog(this.engine, goal, onPlayed, fix);
  }

  async change(change: Partial<Settings>) {
    // The words may have been confirmed in the meantime.
    const { settings } = await this.engine.player();
    await this.engine.changeSettings({ ...settings, ...change });
    this.player = await this.engine.player();
    if ("language" in change) {
      this.setLanguage();
      this.build();
    }
    this.drawTop(true);
    await this.installation.reload();
  }

  async showPhrase() {
    await showPhrase(this.engine, this.player);
    this.player = await this.engine.player();
    // The player can be removed there, and then a new one is needed first.
    if (this.player.state !== "ready") return this.open();
    this.shown.draw();
  }

  async refresh() {
    if (this.isLoading) return;
    this.isLoading = true;
    this.body.ariaBusy = "true";
    let list: ServerList;
    try {
      list = await this.engine.servers();
    } catch (error) {
      const { servers = [], projects = [] } = this.list ?? {};
      list = { servers, projects, asked: 0, problem: toProblem(error) };
    }
    if (!this.list) await this.servers?.loader?.finish();
    this.list = list;
    this.isLoading = false;
    this.body.ariaBusy = null;
    this.entries = group(this.list.servers, this.list.projects, this.look.has_own_servers);
    // Not there yet while somebody is choosing a name.
    this.servers?.update();
    if (this.shown instanceof ModulesPage) this.shown.draw();
    // Something else may have been open before.
    if (!this.servers) return;
    this.showWanted(true);
    this.offerUpdate();
    this.offerMissing();
  }
}

try {
  const engine = await connect();
  const look = await engine.look();
  applyBrand(look);
  const [version, player] = await Promise.all([engine.version(), engine.player()]);
  await new Launcher(engine, look, version, player).start();
} catch (error) {
  chooseLanguage(null, navigator.languages);
  app.replaceChildren(
    titleBar(document.title, "", null),
    el("main", { class: "page" }, problemView(toProblem(error))),
  );
}

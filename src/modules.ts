// The page with the multiplayer modules and the rest that a game needs.
import type { Context } from "./context";
import { el } from "./dom";
import { icon } from "./icons";
import { folder } from "./installed";
import { layerText } from "./dialogs";
import { chipLines, gameLines, line } from "./needs";
import { number, t } from "./texts";

export class ModulesPage {
  readonly element = el("main", { class: "page" });
  /** Modules that were not in the folder that the player chose. */
  private readonly wrong = new Set<string>();

  constructor(private readonly context: Context) {
    this.draw();
  }

  draw() {
    const { look, player, installation } = this.context;
    const { isSearching } = installation;
    const ready = look.clients.filter(({ name }) => installation.files(name).length > 0).length;
    const state = isSearching ? t("modules.searching") : t("modules.ready", { ready, all: look.clients.length });
    const missing = installation.toDownload();
    const search = () => {
      this.wrong.clear();
      void installation.search();
    };
    const toSettings = () =>
      el("button", { type: "button", onclick: () => this.context.go("settings") }, t("change"));
    this.element.replaceChildren(
      el(
        "div",
        { class: "heading" },
        el("div", {}, el("h1", {}, t("modules")), el("p", { role: "status" }, state)),
        el(
          "div",
          { class: "actions" },
          missing.length > 0 &&
            el(
              "button",
              { type: "button", class: "primary", onclick: () => this.context.offer(missing) },
              icon("download"),
              t("modules.download"),
            ),
          el(
            "button",
            { type: "button", class: missing.length > 0 ? "" : "primary", disabled: isSearching, onclick: search },
            icon("refresh"),
            t(isSearching ? "searching" : "modules.search"),
          ),
        ),
      ),
      el("div", { class: isSearching ? "rail busy" : "rail", "aria-hidden": "true" }),
      el("div", { class: "modules" }, ...look.clients.map(({ name, game }) => this.card(name, game))),
      ...(look.layers.length > 0 ? [el("h2", {}, t("layers")), el("ul", { class: "card checks" }, ...look.layers.map(({ name }) => this.layer(name)))] : []),
      el("h2", {}, t("modules.needs")),
      el("ul", { class: "card checks" }, ...gameLines(look, installation, toSettings), ...chipLines(player)),
    );
  }

  /** One compatibility layer, with what the player can do about it. */
  private layer(name: string): HTMLElement {
    const { look, installation } = this.context;
    const copies = installation.found.layers.filter((layer) => layer.name === name && layer.is_ready);
    const isUsed = copies.some(({ is_chosen }) => is_chosen);
    const [first] = copies;
    const newer = installation.layerUpdate(name);
    const canDownload = installation.layersToDownload().includes(name);
    const state = isUsed
      ? t("layer.used")
      : first
        ? t("module.ready")
        : t(installation.isSearching ? "searching" : canDownload ? "layer.can_download" : "layer.by_hand");
    const button = (text: string, onclick: () => void) => el("button", { type: "button", onclick }, text);
    return line(
      isUsed ? "good" : "open",
      name,
      [state, newer && t("layer.newer", { version: newer }), layerText(look, name)].filter(Boolean).join(" · "),
      ...(first && !isUsed ? [button(t("layer.use"), () => void this.context.change({ layer: first.program }))] : []),
      ...(newer ? [button(t("update"), () => this.context.offerLayerUpdates())] : []),
      ...(canDownload ? [button(t("download"), () => this.context.offerLayers())] : []),
    );
  }

  private card(name: string, game: string): HTMLElement {
    const { look, installation } = this.context;
    const { isSearching } = installation;
    const files = installation.files(name);
    const [file] = files;
    const entries = this.context.entries.filter((entry) => entry.game === game);
    const servers = entries.reduce((count, entry) => count + entry.servers.length, 0);
    const projects = entries.filter(({ isProject }) => isProject).length;
    const hasDownload = installation.hasDownload(name);
    const mark =
      file !== undefined
        ? el("span", { class: "pill good" }, t("module.ready"))
        : isSearching
          ? el("span", { class: "pill" }, t("searching"))
          : el("span", { class: hasDownload ? "pill" : "pill bad" }, t("module.missing"));
    const missing = t(isSearching ? "modules.searching" : hasDownload ? "client.download" : "module.missing_text");
    const copies = el(
      "select",
      { "aria-label": t("module.copies"), onchange: () => void this.choose(name, copies.value) },
      ...files.map((copy) => el("option", { value: copy }, folder(copy))),
    );
    const place =
      files.length > 1
        ? el("label", { class: "copies" }, `${t("module.copies")}: ${number(files.length)}`, copies)
        : el("p", { class: "path" }, file !== undefined ? folder(file) : missing);
    const download = () =>
      this.context.play({ id: null, name, client: name, picture: null, onDownloaded: (file) => void this.choose(name, file) });
    const open = () => this.context.play({ id: null, name, client: name, picture: null });
    return el(
      "article",
      { class: "card" },
      el("div", { class: "title" }, el("h2", {}, name), mark),
      place,
      this.wrong.has(name) && el("p", { class: "warning", role: "alert" }, t("module.not_there", { name })),
      el(
        "div",
        { class: "foot" },
        el("span", {}, t("module.servers", { projects: number(projects), servers: number(servers) })),
        el(
          "button",
          { type: "button", onclick: () => void this.chooseFolder(name) },
          icon("folder"),
          t(file !== undefined ? "module.other_folder" : "module.folder"),
        ),
        hasDownload &&
          !isSearching &&
          !installation.isDownloaded(name) &&
          el("button", { type: "button", title: t("module.download_text"), onclick: download }, icon("download"), t("download")),
        look.starts_alone &&
          file !== undefined &&
          el("button", { type: "button", title: t("open_game.text"), onclick: open }, t("open_game")),
      ),
    );
  }

  private async chooseFolder(name: string) {
    const { engine } = this.context;
    const directory = await engine.chooseDirectory();
    if (directory === null) return;
    const file = await engine.clientIn(name, directory).catch(() => null);
    if (file === null) {
      this.wrong.add(name);
      this.draw();
    } else {
      await this.choose(name, file);
    }
  }

  private async choose(name: string, file: string) {
    this.wrong.delete(name);
    const { clients } = this.context.player.settings;
    await this.context.change({ clients: { ...clients, [name]: file } });
  }
}

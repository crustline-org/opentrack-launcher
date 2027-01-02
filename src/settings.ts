// The page with the settings. Every change is saved at once.
import type { Context } from "./context";
import { nicknameField, problemView } from "./dialogs";
import { el } from "./dom";
import type { Game, Layer, Settings } from "./engine";
import { toProblem } from "./engine";
import { icon } from "./icons";
import { chooseLanguage, LANGUAGES, t, time } from "./texts";

export class SettingsPage {
  readonly element = el("main", { class: "page narrow" });
  private hasWrongFolder = false;
  private readonly version = el("div", { class: "row" });

  constructor(private readonly context: Context) {
    this.draw();
  }

  draw() {
    const { look, player } = this.context;
    const section = (title: string, ...rows: (HTMLElement | false)[]) => {
      const shown = rows.filter((row) => row !== false);
      return shown.length > 0 ? [el("h2", {}, title), el("div", { class: "card rows" }, ...shown)] : [];
    };
    const words = el(
      "button",
      { type: "button", onclick: () => void this.context.showPhrase() },
      t("phrase.show"),
    );
    const modules = el(
      "button",
      { type: "button", onclick: () => this.context.go("modules") },
      t("fix.modules"),
    );
    this.drawVersion();
    this.element.replaceChildren(
      el("h1", {}, t("settings")),
      ...section(
        t("settings.player"),
        this.nickname(),
        player.state === "ready" &&
          this.row(t("settings.words"), t(player.settings.phrase_saved ? "settings.words_safe" : "settings.words_at_risk"), words),
      ),
      ...section(t("settings.launcher"), this.version, this.language()),
      ...section(
        t("settings.start"),
        look.asks_for_game && this.game(),
        look.uses_layers && this.layer(),
        look.clients.length > 0 && this.row(t("modules"), t("settings.modules_text"), modules),
      ),
      el(
        "div",
        { class: "links" },
        ...look.links.map((link, index) =>
          el(
            "button",
            { type: "button", class: "quiet", onclick: () => void this.context.engine.openLink(index) },
            link.icon === null ? icon("link") : el("img", { src: link.icon, alt: "" }),
            link.label,
          ),
        ),
      ),
    );
  }

  /** Which launcher this is, and whether there is a newer one. */
  drawVersion() {
    const { version, newer } = this.context;
    const { number, build, is_release } = version;
    const name = [
      t("version", { version: number }),
      ...(build === "" ? [] : [t(is_release ? "version.build" : "version.trial", { build })]),
    ].join(" · ");
    const state = () => {
      if (!version.updates_itself) return t("version.by_hand");
      if (newer.isLooking) return t("version.checking");
      if (newer.update) return t("version.found", { version: newer.update.version });
      if (newer.hasFailed || !newer.at) return t("version.failed");
      return t("version.newest", { time: time(newer.at) });
    };
    const look = el(
      "button",
      { type: "button", disabled: newer.isLooking, onclick: () => void this.context.lookForUpdate() },
      t("version.check"),
    );
    const install = el(
      "button",
      { type: "button", class: "primary", onclick: () => this.context.showUpdate() },
      t("launcher_update"),
    );
    const row = this.row(name, state(), version.updates_itself && (newer.update ? install : look));
    this.version.replaceChildren(...row.children);
  }

  private row(title: string, text: string, ...fields: (HTMLElement | false)[]): HTMLElement {
    const heading = el("strong", {}, title);
    return el(
      "div",
      { class: "row" },
      el("div", { class: "text" }, heading, el("p", {}, text)),
      el("div", { class: "fields" }, ...fields),
    );
  }

  /** Saves, or shows below the row why it was refused. */
  private async save(row: HTMLElement, change: Partial<Settings>): Promise<boolean> {
    row.querySelector(".problem")?.remove();
    try {
      await this.context.change(change);
      return true;
    } catch (error) {
      row.append(problemView(toProblem(error)));
      return false;
    }
  }

  private nickname(): HTMLElement {
    const { settings } = this.context.player;
    const field = nicknameField(settings.nickname);
    field.setAttribute("aria-label", t("settings.nickname"));
    const row = this.row(t("settings.nickname"), t("settings.nickname_text"), field);
    field.addEventListener("change", () => void this.save(row, { nickname: field.value.trim() }));
    field.addEventListener("keydown", ({ key }) => {
      if (key === "Enter") field.blur();
    });
    return row;
  }

  private language(): HTMLElement {
    const { settings } = this.context.player;
    const field = el(
      "select",
      { "aria-label": t("settings.language") },
      el("option", { value: "" }, t("settings.language_system")),
      ...Object.entries(LANGUAGES).map(([code, texts]) => el("option", { value: code }, texts.language)),
    );
    field.value = settings.language ?? "";
    const row = this.row(t("settings.language"), t("settings.language_text"), field);
    field.addEventListener("change", () => {
      const language = field.value || null;
      chooseLanguage(language, navigator.languages);
      void this.save(row, { language });
    });
    return row;
  }

  private game(): HTMLElement {
    const { engine, installation } = this.context;
    const { games } = installation.found;
    const text = ({ directory, name }: Game) => (name === "" ? directory : `${name} · ${directory}`);
    const field = el(
      "select",
      { "aria-label": t("game") },
      ...games.map((game) => el("option", { value: game.directory, selected: game.is_chosen }, text(game))),
      games.length === 0 && el("option", { value: "" }, t(installation.isSearching ? "searching" : "game.missing")),
    );
    const choose = async () => {
      const directory = await engine.chooseDirectory();
      if (directory === null) return;
      const chosen = await engine.gameIn(directory).catch(() => null);
      this.hasWrongFolder = chosen === null;
      if (chosen) await this.save(row, { game_directory: chosen.directory });
      else this.draw();
    };
    const button = el("button", { type: "button", onclick: () => void choose() }, t("module.folder"));
    const row = this.row(t("game"), t("settings.game_text"), field, button);
    if (this.hasWrongFolder) row.append(el("p", { class: "warning", role: "alert" }, t("game.not_there")));
    field.addEventListener("change", () => {
      this.hasWrongFolder = false;
      void this.save(row, { game_directory: field.value || null });
    });
    return row;
  }

  private layer(): HTMLElement {
    const { engine, installation, look, player } = this.context;
    const { layers } = installation.found;
    const text = ({ name, note, is_ready }: Layer) =>
      [name, note, !is_ready && t("settings.layer_gone")].filter(Boolean).join(" · ");
    const field = el(
      "select",
      { "aria-label": t("layer") },
      ...layers.map((layer) =>
        el("option", { value: layer.program, title: layer.program, selected: layer.is_chosen }, text(layer)),
      ),
      layers.length === 0 && el("option", { value: "" }, t(installation.isSearching ? "searching" : "layer.missing")),
    );
    const add = async () => {
      const program = await engine.chooseProgram();
      if (program === null) return;
      const { added_layers } = player.settings;
      const isKnown = layers.some((layer) => layer.program === program) || added_layers.includes(program);
      await this.save(row, { layer: program, added_layers: isKnown ? added_layers : [...added_layers, program] });
    };
    const button = el("button", { type: "button", onclick: () => void add() }, t("settings.add"));
    const more = el("button", { type: "button", onclick: () => this.context.offerLayers() }, t("download"));
    const renew = el("button", { type: "button", onclick: () => this.context.offerLayerUpdates() }, t("update"));
    const hint = t(look.layers.some(({ has_download }) => has_download) ? "settings.layer_hint_download" : "settings.layer_hint");
    const row = this.row(t("layer"), hint, field, button, installation.layersToDownload().length > 0 && more, installation.found.layer_updates.length > 0 && renew);
    field.addEventListener("change", () => void this.save(row, { layer: field.value || null }));
    return row;
  }
}

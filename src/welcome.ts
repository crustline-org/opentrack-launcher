// What somebody sees who has no player yet: a name and a key on the left, and
// what the launcher finds on this computer on the right.
import { nicknameField, showPhraseHere, submit } from "./dialogs";
import { el } from "./dom";
import type { Engine, Look, Player } from "./engine";
import { type Installation } from "./installed";
import { loader } from "./loader";
import { needs } from "./needs";
import { t } from "./texts";

/** Resolves when there is a player. */
export function welcome(
  engine: Engine,
  look: Look,
  player: Player,
  installation: Installation,
  place: HTMLElement,
): Promise<void> {
  const form = el("section", { class: "form" });
  const search = el("section", { class: "search" });
  const sign = installation.isSearching ? loader() : null;
  const draw = () => {
    const { isSearching } = installation;
    if (!isSearching) void sign?.finish();
    search.replaceChildren(
      el("h2", {}, t(isSearching ? "welcome.searching" : "welcome.found")),
      el("p", {}, t(isSearching ? "welcome.searching_text" : "welcome.found_text")),
      sign?.element ?? el("div", { class: isSearching ? "rail busy" : "rail", "aria-hidden": "true" }),
      el("ul", { class: "checks" }, ...needs(look, player, installation)),
    );
  };
  draw();
  installation.onChange = draw;
  const hasSearch = look.asks_for_game || look.uses_layers || look.clients.length > 0;
  place.replaceChildren(el("main", { class: "welcome" }, form, hasSearch && search));
  return player.in_service ? inService(engine, player, form) : inFile(engine, player, form);
}

/** The window of the service makes the player, or takes it from this launcher. */
function inService(engine: Engine, player: Player, place: HTMLElement): Promise<void> {
  return new Promise((resolve) => {
    const kind = player.state === "unmoved" ? "move" : "service";
    const nickname = nicknameField(player.settings.nickname);
    const form = el(
      "form",
      {},
      el("h1", {}, t(`${kind}.title`)),
      el("p", {}, t(`${kind}.text`)),
      el("label", {}, t("welcome.nickname"), nickname),
      el("p", { class: "hint" }, t("service.window")),
      el("div", { class: "actions" }, el("button", { class: "primary large" }, t("continue"))),
    );
    submit(form, async () => {
      const { settings } = await engine.player();
      await engine.changeSettings({ ...settings, nickname: nickname.value.trim() });
      // Another launcher may have made the player already.
      if (player.state !== "ready") await engine.openWords();
      resolve();
    });
    place.replaceChildren(form);
    nickname.focus();
  });
}

function inFile(engine: Engine, player: Player, place: HTMLElement): Promise<void> {
  return new Promise((resolve) => {
    const nickname = nicknameField(player.settings.nickname);
    const saveNickname = async () => {
      const { settings } = await engine.player();
      await engine.changeSettings({ ...settings, nickname: nickname.value.trim() });
    };

    const start = () => {
      const form = el(
        "form",
        {},
        el("h1", {}, t("welcome.title")),
        el("p", {}, t("welcome.text")),
        el("label", {}, t("welcome.nickname"), nickname),
        el(
          "div",
          { class: "actions" },
          el("button", { class: "primary large" }, t("welcome.create")),
          el("button", { type: "button", class: "large", onclick: restore }, t("welcome.restore")),
        ),
      );
      submit(form, async () => {
        await saveNickname();
        await engine.createPlayer();
        await showPhraseHere(engine);
        resolve();
      });
      place.replaceChildren(form);
      nickname.focus();
    };

    const restore = () => {
      const words = el("textarea", {
        rows: 4,
        required: true,
        autocomplete: "off",
        spellcheck: "false",
        "aria-label": t("restore.text"),
      });
      const form = el(
        "form",
        {},
        el("h1", {}, t("restore.title")),
        el("p", {}, t("restore.text")),
        words,
        el("label", {}, t("welcome.nickname"), nickname),
        el(
          "div",
          { class: "actions" },
          el("button", { class: "primary large" }, t("restore.action")),
          el("button", { type: "button", class: "large", onclick: start }, t("back")),
        ),
      );
      submit(form, async () => {
        await saveNickname();
        await engine.restorePlayer(words.value);
        resolve();
      });
      place.replaceChildren(form);
      words.focus();
    };

    start();
  });
}

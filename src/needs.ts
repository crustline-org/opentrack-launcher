// The lines that say what is there for a game and what is missing.
import { el } from "./dom";
import type { Look, Player } from "./engine";
import { icon, type Icon } from "./icons";
import { folder, type Installation } from "./installed";
import { t } from "./texts";

export type Mark = "good" | "bad" | "open";
const MARKS: Record<Mark, Icon> = { good: "check", bad: "cross", open: "question" };

export function line(mark: Mark, title: string, text: string, ...actions: HTMLElement[]): HTMLElement {
  return el(
    "li",
    {},
    el("span", { class: `mark ${mark}` }, icon(MARKS[mark])),
    el("div", {}, el("strong", {}, title), text !== "" && el("p", {}, text)),
    ...actions,
  );
}

/** The game and the compatibility layer. */
export function gameLines(look: Look, installation: Installation, action?: () => HTMLElement): HTMLElement[] {
  const { game, layer, isSearching } = installation;
  const actions = action ? [action] : [];
  const need = (kind: "game" | "layer", text: string | null) =>
    text !== null
      ? line("good", t(kind), text, ...actions.map((make) => make()))
      : isSearching
        ? line("open", t(kind), t("searching"))
        : line("bad", t(`${kind}.missing`), t(`${kind}.missing_text`), ...actions.map((make) => make()));
  const gameText = game && [game.name, game.directory].filter(Boolean).join(" · ");
  return [
    ...(look.asks_for_game ? [need("game", gameText)] : []),
    ...(look.uses_layers ? [need("layer", layer && `${layer.name} · ${layer.program}`)] : []),
  ];
}

/** The chip in which the service keeps the key. */
export function chipLines(player: Player): HTMLElement[] {
  if (!player.in_service) return [];
  return [
    player.has_chip
      ? line("good", t("chip.found"), "")
      : line("bad", t("chip.missing"), t("chip.missing_text")),
  ];
}

/** All of it, with the modules. */
export function needs(look: Look, player: Player, installation: Installation): HTMLElement[] {
  const clients = look.clients.map(({ name }) => {
    const [file] = installation.files(name);
    if (file !== undefined) return line("good", name, folder(file));
    return line("open", name, t(installation.isSearching ? "searching" : installation.hasDownload(name) ? "client.download" : "client.not_found"));
  });
  return [...gameLines(look, installation), ...clients, ...chipLines(player)];
}

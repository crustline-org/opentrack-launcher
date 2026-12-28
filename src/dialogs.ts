import { el } from "./dom";
import type { Engine, Player, Problem, Stage } from "./engine";
import { toProblem } from "./engine";
import { loader } from "./loader";
import { describe, t } from "./texts";

/** Problems whose detail is meant for the player and not only for experts. */
const EXPLAINED = new Set(["refused", "does_not_fit", "client_missing", "layer_unfit"]);

/** Where the player can do something about a problem. */
const FIXES: Record<string, "modules" | "settings"> = {
  client_missing: "modules",
  layer_missing: "settings",
  layer_unfit: "settings",
  game_missing: "settings",
  game_failed: "settings",
};

export function problemView(problem: Problem): HTMLElement {
  const isExplained = EXPLAINED.has(problem.code);
  return el(
    "div",
    { class: "problem", role: "alert" },
    el("p", {}, describe(problem.code)),
    isExplained && el("p", { class: "quote" }, problem.detail),
    !isExplained &&
      problem.detail !== "" &&
      // Why a game did not start is often something the player can change.
      el("details", { open: problem.code === "game_failed" }, el("summary", {}, t("problem.detail")), el("p", {}, problem.detail)),
  );
}

/**
 * A dialog over everything but the title bar, so that the window can always be
 * moved and closed. `close` removes it.
 */
export function openDialog(title: string, canCancel: boolean, onCancel = () => {}, picture: HTMLElement | null = null) {
  const body = el("div", { class: "dialog-body" });
  const heading = el("h2", { id: "dialog-title" }, title);
  const dialog = el("dialog", { "aria-labelledby": "dialog-title", "aria-modal": "true" }, picture, heading, body);
  const overlay = el("div", { class: "overlay" }, dialog);
  const behind = [...document.querySelectorAll<HTMLElement>(".body, .title-bar nav, .title-bar .me, .overlay")].filter((element) => !element.inert);
  const focused = document.activeElement;
  const onKey = (event: KeyboardEvent) => {
    if (event.key !== "Escape" || !canCancel || overlay.inert) return;
    // The dialog behind this one stays open.
    event.stopImmediatePropagation();
    close();
    onCancel();
  };
  const close = () => {
    document.removeEventListener("keydown", onKey, true);
    overlay.remove();
    for (const element of behind) element.inert = false;
    if (focused instanceof HTMLElement) focused.focus();
  };
  for (const element of behind) element.inert = true;
  document.addEventListener("keydown", onKey, true);
  document.body.append(overlay);
  dialog.show();
  return { body, heading, close };
}

/** Runs an action of a form once at a time and shows what went wrong. */
export function submit(form: HTMLFormElement, action: () => Promise<void>) {
  const place = el("div", { class: "form-problem" });
  form.querySelector(".actions")!.before(place);
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    if (form.inert) return;
    form.inert = true;
    place.replaceChildren();
    try {
      await action();
    } catch (error) {
      place.replaceChildren(problemView(toProblem(error)));
    } finally {
      form.inert = false;
    }
  });
}

export function nicknameField(value: string): HTMLInputElement {
  return el("input", { value, maxlength: 24, required: true, autocomplete: "off", spellcheck: "false" });
}

/** Shows the recovery phrase, here or in the window of the service. */
export function showPhrase(engine: Engine, player: Player): Promise<void> {
  return player.in_service ? showPhraseInService(engine) : showPhraseHere(engine);
}

async function showPhraseInService(engine: Engine): Promise<void> {
  const { body, close } = openDialog(t("phrase.title"), false);
  body.replaceChildren(el("p", { role: "status" }, t("service.window")));
  try {
    await engine.openWords();
  } catch (error) {
    const problem = toProblem(error);
    // Whoever removes the player in the window knows that it is gone.
    if (problem.code !== "no_player") {
      await new Promise<void>((resolve) => {
        const done = el("button", { type: "button", class: "primary", onclick: () => resolve() }, t("close"));
        body.replaceChildren(problemView(problem), el("div", { class: "actions" }, done));
        done.focus();
      });
    }
  }
  close();
}

/** Asks as well whether it is written down. */
export async function showPhraseHere(engine: Engine): Promise<void> {
  const [phrase, player] = await Promise.all([engine.phrase(), engine.player()]);
  return new Promise((resolve) => {
    const finish = () => {
      close();
      resolve();
    };
    const { body, close } = openDialog(t("phrase.title"), true, resolve);
    const saved = el("input", { type: "checkbox", checked: player.settings.phrase_saved });
    const form = el(
      "form",
      {},
      el("p", {}, t("phrase.text")),
      el("ol", { class: "phrase" }, ...phrase.split(" ").map((word) => el("li", {}, word))),
      el("p", { class: "warning" }, t("phrase.warning")),
      el("label", { class: "check" }, saved, t("phrase.saved")),
      el("div", { class: "actions" }, el("button", { class: "primary" }, t("continue"))),
    );
    submit(form, async () => {
      await engine.changeSettings({ ...player.settings, phrase_saved: saved.checked });
      finish();
    });
    body.replaceChildren(form);
  });
}

const STAGES: Stage[] = ["signing_in", "starting", "running"];

/** What the player wants to play. Without an id, only the game starts. */
export interface Goal {
  id: string | null;
  name: string;
  /** Only without an id: the module. */
  client: string | null;
  picture: HTMLElement | null;
}

/** Signs in and starts the game. `onFix` opens the page where a problem can be solved. */
export function playDialog(engine: Engine, goal: Goal, onPlayed: () => void, onFix: (page: "modules" | "settings") => void) {
  const { body, close } = openDialog(goal.name, false, undefined, goal.picture);
  const button = (text: string, isPrimary: boolean, onclick: () => void) =>
    el("button", { type: "button", class: isPrimary ? "primary" : "", onclick }, text);
  const fix = (page: "modules" | "settings") => {
    close();
    onFix(page);
  };

  const attempt = async (acceptUnknown: boolean) => {
    const steps = goal.id === null ? STAGES.slice(1) : STAGES;
    const lines = steps.map((stage) => el("li", {}, t(`stage.${stage}`)));
    const actions = el("div", { class: "actions" });
    const sign = loader();
    const show = (stage: Stage) => {
      const place = steps.indexOf(stage);
      lines.forEach((line, index) => {
        const isDone = index < place || (index === place && stage === "running");
        line.className = isDone ? "done" : index === place ? "current" : "";
      });
      // The game goes on without this dialog. Before, nothing can be stopped.
      if (stage === "running") void sign?.finish();
      if (stage === "running") actions.replaceChildren(button(t("close"), false, close));
    };
    show(steps[0]!);
    const stages = el("ol", { class: "stages", role: "status" }, ...lines);
    body.replaceChildren(el("div", { class: "going" }, stages, sign?.element ?? null), actions);
    try {
      await engine.play(goal.id, goal.client, acceptUnknown, show);
      close();
    } catch (error) {
      const problem = toProblem(error);
      const page = FIXES[problem.code];
      const isQuestion = problem.code === "unknown_fit";
      const isFinal = problem.code === "refused" || problem.code === "does_not_fit";
      body.replaceChildren(
        problemView(problem),
        el(
          "div",
          { class: "actions" },
          button(isQuestion ? t("cancel") : t("close"), isFinal, close),
          page !== undefined && button(t(`fix.${page}`), true, () => fix(page)),
          !isFinal &&
            button(t(isQuestion ? "try_anyway" : "again"), page === undefined, () => void attempt(isQuestion)),
        ),
      );
    }
    onPlayed();
  };
  void attempt(false);
}

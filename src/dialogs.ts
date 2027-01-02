import { el } from "./dom";
import type { Engine, Look, NewLauncher, Offer, Player, Progress, Problem, Stage } from "./engine";
import { toProblem } from "./engine";
import { loader } from "./loader";
import { describe, megabytes, t } from "./texts";

/** Problems whose detail is meant for the player and not only for experts. */
const EXPLAINED = new Set(["refused", "does_not_fit", "client_missing", "layer_unfit"]);

/** What the brand says about a layer, and which modules work with it. */
export function layerText(look: Look, name: string): string {
  const layer = look.layers.find((layer) => layer.name === name);
  if (!layer || look.clients.length === 0) return layer?.note ?? "";
  const fitting = layer.clients === null ? t("layer.fits_all") : t("layer.fits", { names: layer.clients.join(", ") });
  return [layer.note, fitting].filter(Boolean).join(" · ");
}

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
  const behind = [...document.querySelectorAll<HTMLElement>(".body, .title-bar nav, .title-bar .me, .title-bar .contact, .overlay")].filter((element) => !element.inert);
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

/** After a link of a site to a server that is not in the list. */
export function goneDialog() {
  const { body, close } = openDialog(t("wanted.gone"), true);
  const done = el("button", { type: "button", class: "primary", onclick: () => close() }, t("close"));
  body.replaceChildren(el("p", {}, t("wanted.gone_text")), el("div", { class: "actions" }, done));
  done.focus();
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
  /** Only downloads the module, and starts nothing. */
  onDownloaded?: (file: string) => void;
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
      if (problem.code === "client_to_download") return void ask(acceptUnknown);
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

  /** `isUpdate`: there is an older version, and the game can start with it. */
  const question = (offer: Offer, isUpdate: boolean, acceptUnknown: boolean) => {
    const about = { name: offer.name, version: offer.version, site: offer.site };
    const size = offer.size === null ? [] : [t("download.size", { size: megabytes(offer.size) })];
    const agree = button(t(isUpdate ? "update" : "download"), true, () => void download(offer, acceptUnknown));
    body.replaceChildren(
      el("p", {}, t(isUpdate ? "update.question" : "download.question", about)),
      el("p", { class: "quote" }, [t(offer.is_signed ? "download.signed" : "download.tried"), ...size].join(" ")),
      el(
        "div",
        { class: "actions" },
        button(t("cancel"), false, close),
        !goal.onDownloaded &&
          (isUpdate
            ? button(t("update.later"), false, () => void attempt(acceptUnknown))
            : button(t("fix.modules_own"), false, () => fix("modules"))),
        agree,
      ),
    );
    agree.focus();
  };

  /** The module comes from its authors only if the player wants that. */
  const ask = async (acceptUnknown: boolean) => {
    body.replaceChildren(el("p", { role: "status" }, t("download.asking")), el("div", { class: "actions" }, button(t("cancel"), false, close)));
    try {
      question(await engine.offer(goal.id, goal.client), false, acceptUnknown);
    } catch (error) {
      failed(toProblem(error), () => void ask(acceptUnknown));
    }
  };

  const failed = (problem: Problem, again: () => void) =>
    body.replaceChildren(
      problemView(problem),
      el(
        "div",
        { class: "actions" },
        button(t("close"), false, close),
        button(t("fix.modules"), false, () => fix("modules")),
        button(t("again"), true, again),
      ),
    );

  const download = async (offer: Offer, acceptUnknown: boolean) => {
    let isStopped = false;
    const stop = () => {
      isStopped = true;
      close();
      void engine.stopDownload();
    };
    const text = el("p", {}, t("download.running", { name: offer.name, version: offer.version }));
    const amount = el("p", { class: "quote" });
    const bar = el("progress", { "aria-label": t("download") });
    const show = ({ done, total }: Progress) => {
      const values = { done: megabytes(done), total: total === null ? "?" : megabytes(total) };
      amount.textContent = t("download.progress", values);
      if (total !== null) [bar.max, bar.value] = [total, done];
    };
    show({ done: 0, total: offer.size });
    body.replaceChildren(text, bar, amount, el("div", { class: "actions" }, button(t("cancel"), false, stop)));
    try {
      const file = await engine.download(goal.id, goal.client, show);
      if (isStopped) return;
      if (goal.onDownloaded) {
        close();
        goal.onDownloaded(file);
      } else {
        await attempt(acceptUnknown);
      }
    } catch (error) {
      if (!isStopped) failed(toProblem(error), () => void download(offer, acceptUnknown));
    }
  };
  const start = async () => {
    if (goal.onDownloaded) return ask(false);
    body.replaceChildren(el("p", { role: "status" }, t("download.asking")));
    const update = await engine.update(goal.id, goal.client).catch(() => null);
    if (update) question(update, true, false);
    else void attempt(false);
  };
  void start();
}

/**
 * Offers modules or layers that are missing, and downloads those that the player
 * wants. `onDone` gets the files that are now there.
 */
export function offerDialog(engine: Engine, look: Look, kind: "modules" | "layers" | "layer_updates", names: string[], onDone: (files: string[]) => void) {
  const isUpdate = kind === "layer_updates";
  const isLayers = kind !== "modules";
  const { body, close } = openDialog(t(isUpdate ? "layers.update_title" : isLayers ? "layers.title" : "missing.title"), false);
  const files: string[] = [];
  const button = (text: string, isPrimary: boolean, onclick: () => void) =>
    el("button", { type: "button", class: isPrimary ? "primary" : "", onclick }, text);
  const rows = names.map((name) => {
    const box = el("input", { type: "checkbox", checked: kind !== "layers", onchange: () => draw() });
    const about = el("span", { class: "about" }, t("missing.asking"));
    const fitting = isLayers && el("span", { class: "about" }, layerText(look, name));
    const element = el("li", {}, el("label", { class: "check" }, box, el("strong", {}, name)), fitting, about);
    return { name, box, about, element, offer: null as Offer | null };
  });
  const actions = el("div", { class: "actions" });
  const wanted = () => rows.filter(({ box, offer }) => box.checked && offer !== null);
  let isStopped = false;
  const finish = () => {
    isStopped = true;
    close();
    onDone(files);
  };
  const draw = () => {
    const size = wanted().reduce((sum, { offer }) => sum + (offer!.size ?? 0), 0);
    const text = size > 0 ? t("missing.download", { size: megabytes(size) }) : t("download");
    const agree = button(text, true, () => void download());
    agree.disabled = wanted().length === 0;
    actions.replaceChildren(button(t("missing.later"), false, finish), agree);
  };
  const ask = async (row: (typeof rows)[number]) => {
    try {
      const offer = await (isLayers ? engine.layerOffer(row.name) : engine.offer(null, row.name));
      row.offer = offer;
      const size = offer.size === null ? [] : [t("missing.size", { size: megabytes(offer.size) })];
      row.about.textContent = [offer.version, offer.site, ...size, ...(offer.is_signed ? [] : [t(isLayers ? "layers.unsigned" : "missing.unsigned")])].join(" · ");
    } catch (error) {
      row.about.textContent = describe(toProblem(error).code);
      row.box.checked = false;
      row.box.disabled = true;
    }
    // The download may have begun already with the others.
    if (!isRunning) draw();
  };
  let isRunning = false;
  const download = async () => {
    isRunning = true;
    const list = wanted();
    for (const { box } of rows) box.disabled = true;
    const stop = () => {
      void engine.stopDownload();
      finish();
    };
    actions.replaceChildren(button(t("cancel"), false, stop));
    let hasFailed = false;
    for (const { name, about, box, offer } of list) {
      const bar = el("progress", { "aria-label": name });
      const amount = el("span", {});
      const show = ({ done, total }: Progress) => {
        amount.textContent = t("download.progress", { done: megabytes(done), total: total === null ? "?" : megabytes(total) });
        if (total !== null) [bar.max, bar.value] = [total, done];
      };
      show({ done: 0, total: offer!.size });
      about.replaceChildren(bar, amount);
      try {
        files.push(await (isLayers ? engine.downloadLayer(name, show) : engine.download(null, name, show)));
        if (isStopped) return;
        about.textContent = t("module.ready");
      } catch (error) {
        if (isStopped) return;
        hasFailed = true;
        box.checked = false;
        about.textContent = describe(toProblem(error).code);
      }
    }
    if (!hasFailed) return finish();
    const again = button(t("close"), true, finish);
    actions.replaceChildren(again);
    again.focus();
  };
  body.replaceChildren(el("p", {}, t(isUpdate ? "layers.update_text" : isLayers ? "layers.text" : "missing.text")), el("ul", { class: "offers" }, ...rows.map(({ element }) => element)), actions);
  draw();
  for (const row of rows) void ask(row);
}

/** Offers a newer version of the launcher itself. */
export function launcherDialog(engine: Engine, { version }: NewLauncher) {
  const { body, close } = openDialog(t("launcher_update.title"), false);
  const button = (text: string, isPrimary: boolean, onclick: () => void) =>
    el("button", { type: "button", class: isPrimary ? "primary" : "", onclick }, text);
  const text = el("p", {}, t("launcher_update.text", { version }));
  const later = () => button(t("launcher_update.later"), false, close);

  const install = async () => {
    const bar = el("progress", { "aria-label": t("launcher_update.title") });
    const amount = el("p", { role: "status" });
    body.replaceChildren(text, bar, amount);
    try {
      // The launcher closes before this returns.
      await engine.installLauncher(({ done, total }) => {
        if (total !== null) [bar.max, bar.value] = [total, done];
        amount.textContent =
          done === total
            ? t("launcher_update.installing")
            : t("download.progress", { done: megabytes(done), total: total === null ? "?" : megabytes(total) });
      });
    } catch (error) {
      const again = button(t("again"), true, () => void install());
      body.replaceChildren(problemView(toProblem(error)), el("div", { class: "actions" }, later(), again));
      again.focus();
    }
  };
  const agree = button(t("launcher_update"), true, () => void install());
  body.replaceChildren(text, el("div", { class: "actions" }, later(), agree));
  agree.focus();
}

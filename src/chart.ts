// A line with the number of players. The numbers come from the engine, which
// has checked them.
import { el } from "./dom";
import type { Series } from "./engine";
import { svg } from "./icons";
import { number, t } from "./texts";

const WIDTH = 640;
const HEIGHT = 80;
/** Free space above the line, so that its top is not cut off. */
const TOP = 4;
const DAY_MS = 86_400_000;

export const peak = ({ players }: Series) => Math.max(0, ...players.map((count) => count ?? 0));

/** Paths of the parts where something was measured. */
function lines({ players }: Series, top: number, kind = ""): string {
  const x = (index: number) => ((index / Math.max(1, players.length - 1)) * WIDTH).toFixed(1);
  const y = (count: number) => (HEIGHT - (count / top) * (HEIGHT - TOP)).toFixed(1);
  let [markup, start] = ["", -1];
  for (let index = 0; index <= players.length; index += 1) {
    const isMeasured = (players[index] ?? null) !== null;
    if (isMeasured && start < 0) start = index;
    if (isMeasured || start < 0) continue;
    const points = players.slice(start, index).map((count, step) => `${x(start + step)} ${y(count!)}`);
    // A single point has no length and would not be seen.
    if (points.length === 1) points.push(points[0]!);
    const path = `M${points.join("L")}`;
    markup += `<path class="area${kind}" d="${path}L${x(index - 1)} ${HEIGHT}L${x(start)} ${HEIGHT}Z"/><path class="line${kind}" d="${path}"/>`;
    start = -1;
  }
  return markup;
}

function picture(series: Series, label: string, part: Series | null = null): SVGSVGElement {
  // Both lines have one scale, so that the part looks as small as it is.
  const top = Math.max(1, peak(series));
  const drawn = lines(series, top) + (part ? lines(part, top, " part") : "");
  const chart = svg(`0 0 ${WIDTH} ${HEIGHT}`, drawn, "chart");
  chart.setAttribute("preserveAspectRatio", "none");
  chart.removeAttribute("aria-hidden");
  chart.setAttribute("role", "img");
  chart.setAttribute("aria-label", `${label}. ${t("peak", { count: number(peak(series)) })}`);
  return chart;
}

/** Only the line, for the small one below the list. */
export const spark = (series: Series) => picture(series, t("history.day"));

/** Some of the players in a chart, with a line of their own. */
export interface Part {
  name: string;
  series: Series;
}

/** With times below it. Tells the numbers under the pointer through `onPoint`. */
export function chart(series: Series, part: Part | null, onPoint: (text: string | null) => void): HTMLElement {
  const { from, step, players } = series;
  const { lang } = document.documentElement;
  const span = step * players.length;
  const isLong = span > 2 * DAY_MS;
  const time = (options: Intl.DateTimeFormatOptions) => {
    const format = new Intl.DateTimeFormat(lang, options);
    return (at: number) => format.format(at);
  };
  const clock = { hour: "2-digit", minute: "2-digit" } as const;
  const tell = time(isLong ? { weekday: "short", ...clock } : clock);
  const name = time(isLong ? { weekday: "short" } : clock);
  const marks = isLong ? Math.round(span / DAY_MS) : 5;
  const labels = Array.from({ length: marks }, (_, index) => {
    // A day has its name in the middle, and an hour stands where it is.
    const place = isLong ? (index + 0.5) / marks : index / (marks - 1);
    return el("span", {}, name(from + place * span));
  });
  const guide = el("span", { class: "guide", hidden: true });
  const area = el("div", { class: "area" }, picture(series, t(isLong ? "history.week" : "history.day"), part?.series), guide);
  area.addEventListener("pointermove", (event) => {
    const { left, width } = area.getBoundingClientRect();
    const place = Math.min(1, Math.max(0, (event.clientX - left) / width));
    const index = Math.round(place * (players.length - 1));
    const count = players[index] ?? null;
    guide.hidden = false;
    guide.style.left = `${(index / Math.max(1, players.length - 1)) * 100}%`;
    const own = part?.series.players[index] ?? null;
    const more = part && own !== null ? ` · ${part.name}: ${number(own)}` : "";
    onPoint(`${tell(from + index * step)}: ${count === null ? t("history.none") : number(count)}${more}`);
  });
  area.addEventListener("pointerleave", () => {
    guide.hidden = true;
    onPoint(null);
  });
  return el("div", { class: "history" }, area, el("div", { class: isLong ? "axis days" : "axis" }, ...labels));
}

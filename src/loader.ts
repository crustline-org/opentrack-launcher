// The sign that something is on its way: the ring of OpenTrack opens, its halves
// are wiped away and drawn again, and it closes when everything is there.
import { el } from "./dom";

/** The halves of the ring in `brand/logo.svg`, in a square of 96. */
const UPPER = "M1.68 55.50A44.31 46.5 0 0 1 73.69 13.13L73.69 35.30L70.15 35.30A27.19 28.75 0 0 0 19.69 55.50Z";
const LOWER = "M94.42 40.19A44.56 46.25 0 0 1 21.69 82.64L21.69 60.83L26.94 60.83A25.5 28.0 0 0 0 74.13 40.19Z";
const MIDDLE = [48.05, 47.85] as const;
/** Where each half starts and ends, in degrees clockwise from the right. Its end is next to the middle once the ring is open. */
const ARCS = [
  [163, 336],
  [342, 517],
] as const;
/** How far each half moves aside, the upper one to the left. */
const ASIDE = 15;
/** From the middle to the edge of the picture. The ring is this wide while it turns. */
const REACH = 62;

/** When the ring starts to open, when the first lap starts, and how long a lap is, in seconds. */
const OPENS = 0.25;
const START = 1.05;
const LAP = 2.4;
/** The part of a lap in which the halves go, and then the one in which they come. */
const STROKE = 0.42;
/** The ring starts to turn this part of a lap before the halves go. */
const LEAD = 0.08;
export const CLOSING = 0.9;
/** Whoever waited less has only seen the logo, and need not see it close. */
const UNNOTICED = 0.35;

export interface Pose {
  /** Half turns. */
  turns: number;
  /** From 0, the logo, to 1. */
  open: number;
  /** How much of each half is there. */
  share: number;
  /** What is there of a half is at the middle, and not at its far end. */
  isNear: boolean;
}

const ease = (part: number) => {
  const x = Math.min(1, Math.max(0, part));
  return x < 0.5 ? 4 * x ** 3 : 1 - (2 - 2 * x) ** 3 / 2;
};

/** While something is loading. It can go on forever. */
export function waiting(seconds: number): Pose {
  const laps = (seconds - START) / LAP;
  const open = ease((seconds - OPENS) / (START - OPENS - 0.2));
  const half = Math.max(0, Math.floor(laps + LEAD));
  const turns = laps + LEAD < 0 ? 0 : half + ease((laps + LEAD - half) / 0.5);
  if (laps < 0) return { turns, open, share: 1, isNear: true };
  const lap = Math.floor(laps);
  const part = laps - lap;
  const share = part < STROKE ? 1 - ease(part / STROKE) : ease((part - STROKE) / STROKE);
  // Into the middle and out of it, and in the next lap to the far ends and back.
  return { turns, open, share, isNear: lap % 2 === 0 };
}

/** From any moment to the logo, in `CLOSING` seconds. */
export function closing(from: Pose, seconds: number): Pose {
  const end = Math.ceil(from.turns - 1e-6);
  return {
    turns: from.turns + (end - from.turns) * ease(seconds / 0.55),
    open: from.open * (1 - ease((seconds - 0.4) / 0.4)),
    share: from.share + (1 - from.share) * ease(seconds / 0.45),
    isNear: from.isNear,
  };
}

function paint(canvas: HTMLCanvasElement, ink: string, { turns, open, share, isNear }: Pose) {
  const pixels = Math.round(canvas.clientWidth * devicePixelRatio);
  if (pixels === 0) return;
  if (canvas.width !== pixels || canvas.height !== pixels) canvas.width = canvas.height = pixels;
  const pen = canvas.getContext("2d")!;
  const scale = pixels / 2 / REACH;
  pen.setTransform(1, 0, 0, 1, 0, 0);
  pen.clearRect(0, 0, pixels, pixels);
  pen.setTransform(scale, 0, 0, scale, pixels / 2, pixels / 2);
  pen.rotate(Math.PI * turns);
  pen.fillStyle = ink;
  for (const [index, shape] of [UPPER, LOWER].entries()) {
    const [start, end] = ARCS[index]!;
    const hidden = (end - start) * (1 - share);
    const radians = (degrees: number) => (degrees * Math.PI) / 180;
    if (share <= 0) continue;
    pen.save();
    pen.translate((index === 0 ? -ASIDE : ASIDE) * open, 0);
    pen.beginPath();
    pen.moveTo(0, 0);
    pen.arc(0, 0, 2 * REACH, radians(isNear ? start + hidden : start), radians(isNear ? end : end - hidden));
    pen.closePath();
    pen.clip();
    pen.translate(-MIDDLE[0], -MIDDLE[1]);
    pen.fill(new Path2D(shape));
    pen.restore();
  }
}

/** The colour of the ring if this logo is ours, and otherwise nothing. */
export function ringColor(logo: string | null): string | null {
  const [head, data] = logo?.split(",") ?? [];
  if (head !== "data:image/svg+xml;base64" || !data) return null;
  const text = atob(data);
  if (!text.includes(UPPER) || !text.includes(LOWER)) return null;
  return /fill="(#[0-9a-f]{6})"/i.exec(text)?.[1] ?? null;
}

let ink: string | null = null;

/** A launcher with another logo has no loader, because ours would be out of place there. */
export function chooseLogo(logo: string | null) {
  ink = ringColor(logo);
}

export class Loader {
  readonly element = el("canvas", { class: "loader", "aria-hidden": "true" });
  private started: number | null = null;
  private closed: { from: Pose; at: number; done: () => void } | null = null;
  private frame = 0;

  constructor(private readonly ink: string) {
    // Also when the page with it is opened again.
    new ResizeObserver(() => this.next()).observe(this.element);
  }

  /** Closes the ring. Resolves when the logo is there, or at once if nobody would see it. */
  finish(): Promise<void> {
    if (this.closed) return Promise.resolve();
    const at = performance.now();
    const seconds = this.started === null ? 0 : (at - this.started) / 1000;
    const isSeen = seconds >= UNNOTICED && this.element.isConnected && !isStill() && !document.hidden;
    return new Promise((done) => {
      this.closed = { from: waiting(seconds), at, done };
      // Nothing is drawn once the window is minimized.
      setTimeout(done, isSeen ? CLOSING * 1000 + 200 : 0);
      this.next();
    });
  }

  private next() {
    cancelAnimationFrame(this.frame);
    this.frame = requestAnimationFrame((now) => this.draw(now));
  }

  private draw(now: number) {
    const { element, closed } = this;
    if (!element.isConnected) return;
    this.started ??= now;
    // The time of a frame can be a little before the time of a call.
    const since = (time: number) => Math.max(0, now - time) / 1000;
    if (isStill()) return paint(element, this.ink, waiting(0));
    paint(element, this.ink, closed ? closing(closed.from, since(closed.at)) : waiting(since(this.started)));
    if (closed && since(closed.at) >= CLOSING) closed.done();
    else this.next();
  }
}

const isStill = () => matchMedia("(prefers-reduced-motion: reduce)").matches;

/** For whoever waits, or nothing for a launcher with another logo. */
export const loader = (): Loader | null => (ink === null ? null : new Loader(ink));

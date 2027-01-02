// The pictures of servers and projects. The engine asks the Hubs for them and
// checks them, because the page itself loads nothing.
import { el } from "./dom";
import type { Engine } from "./engine";

const AT_ONCE = 4;

/** Letters for whoever has no picture: "Quiet Shore" is "QS". */
export function initials(name: string): string {
  // Numbers and signs say little, so they count only if there is nothing else.
  const words = name.match(/\p{L}+/gu) ?? name.trim().split(/\s+/);
  const [first = "", second = ""] = words;
  const letters = second ? [first, second].map((word) => [...word][0] ?? "") : [...first].slice(0, 2);
  return letters.join("").toLocaleUpperCase();
}

export class Pictures {
  private readonly known = new Map<string, Promise<string | null>>();
  private readonly waiting: (() => void)[] = [];
  private running = 0;

  constructor(private readonly engine: Engine) {}

  /** The letters stay until the picture is there, or for good. */
  show({ name, picture }: { name: string; picture: string | null }): HTMLElement {
    const place = el("span", { class: "picture", "aria-hidden": "true" }, initials(name));
    if (picture !== null) {
      void this.load(picture).then((address) => {
        if (address === null) return;
        const image = el("img", { src: address, alt: "", draggable: "false" });
        // Cut to a banner, a logo cannot be read.
        image.onload = () => image.classList.toggle("logo", image.naturalWidth < image.naturalHeight * 1.2);
        place.replaceChildren(image);
      });
    }
    return place;
  }

  private load(hash: string): Promise<string | null> {
    let loaded = this.known.get(hash);
    if (!loaded) {
      loaded = this.fetch(hash);
      this.known.set(hash, loaded);
    }
    return loaded;
  }

  private async fetch(hash: string): Promise<string | null> {
    if (this.running >= AT_ONCE) await new Promise<void>((resolve) => this.waiting.push(resolve));
    this.running += 1;
    const address = await this.engine.picture(hash).catch(() => null);
    this.running -= 1;
    this.waiting.shift()?.();
    // A Hub may have it later.
    if (address === null) this.known.delete(hash);
    return address;
  }
}

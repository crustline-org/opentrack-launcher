// Line icons on a grid of 24. They take the colour of the text around them.
const ICONS = {
  star: '<path d="M12 4l2.5 5 5.5.8-4 3.9.9 5.5-4.9-2.6-4.9 2.6.9-5.5-4-3.9 5.5-.8z"/>',
  search: '<circle cx="11" cy="11" r="6"/><path d="M16 16l4 4"/>',
  check: '<path d="M5 12.5l4.5 4.5L19 7.5"/>',
  cross: '<path d="M7 7l10 10M17 7L7 17"/>',
  question: '<path d="M9 9.5a3 3 0 1 1 4.4 2.6c-.9.5-1.4 1-1.4 2M12 17.5h.01"/>',
  refresh: '<path d="M19 12a7 7 0 1 1-2.1-5M19 4v4h-4"/>',
  warning: '<path d="M12 4l9 16H3zM12 10v4M12 17v.1"/>',
  folder: '<path d="M3 7a1 1 0 0 1 1-1h5l2 2.5h9a1 1 0 0 1 1 1V18a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1z"/>',
  download: '<path d="M12 4v11M7 11l5 5 5-5M5 20h14"/>',
  down: '<path d="M5 9l7 7 7-7"/>',
  up: '<path d="M5 15l7-7 7 7"/>',
  link: '<path d="M14 5h5v5M19 5l-8 8M17 14v5H5V7h5"/>',
  minimize: '<path d="M5 12h14"/>',
  maximize: '<path d="M6 6h12v12H6z"/>',
} as const;

export type Icon = keyof typeof ICONS;

/** Only the texts above become markup, never anything from a server. */
export function icon(name: Icon): SVGSVGElement {
  return svg("0 0 24 24", ICONS[name], "icon");
}

/** `markup` must come from this program. */
export function svg(viewBox: string, markup: string, className: string): SVGSVGElement {
  const element = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  element.setAttribute("viewBox", viewBox);
  element.setAttribute("class", className);
  element.setAttribute("aria-hidden", "true");
  element.innerHTML = markup;
  return element;
}

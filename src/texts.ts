import en from "./locales/en.json";
import ru from "./locales/ru.json";

export type Key = keyof typeof en;

/** To add a language, add its file here. The tests compare it with English. */
export const LANGUAGES: Record<string, Record<Key, string>> = { en, ru };

let current: Record<Key, string> = en;

/** Uses the language that was chosen, or the first one of the system that exists. */
export function chooseLanguage(chosen: string | null, system: readonly string[]): string {
  const wanted = [chosen, ...system.map((name) => name.split("-")[0]!.toLowerCase())];
  const language = wanted.find((name) => name !== null && Object.hasOwn(LANGUAGES, name)) ?? "en";
  current = LANGUAGES[language]!;
  return language;
}

export function t(key: Key, values: Record<string, string | number> = {}): string {
  return current[key].replace(/\{(\w+)\}/g, (whole, name: string) => String(values[name] ?? whole));
}

/** The text for a problem. A code that is not known yet has a general one. */
export function describe(code: string): string {
  const key = `problem.${code}`;
  return key in current ? current[key as Key] : t("problem.other");
}

/** A number as people write it in the language of the interface. */
export const number = (value: number) => value.toLocaleString(document.documentElement.lang);

/** The size of a file, with one digit after the point. */
export const megabytes = (bytes: number) =>
  (bytes / 1e6).toLocaleString(document.documentElement.lang, { minimumFractionDigits: 1, maximumFractionDigits: 1 });

/** A day without the time. */
export const date = (at: number) => new Date(at).toLocaleDateString(document.documentElement.lang);

/** The time of the day, without seconds. */
export const time = (at: Date) =>
  at.toLocaleTimeString(document.documentElement.lang, { hour: "2-digit", minute: "2-digit" });

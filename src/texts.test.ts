import { expect, test } from "vitest";
import { chooseLanguage, describe, LANGUAGES, t } from "./texts";
import problem from "../crates/engine/src/problem.rs?raw";

const placeholders = (text: string) => [...text.matchAll(/\{\w+\}/g)].map(String).sort();

test("every language has the same texts with the same placeholders", () => {
  const english = LANGUAGES["en"]!;
  for (const texts of Object.values(LANGUAGES)) {
    expect(Object.keys(texts).sort()).toEqual(Object.keys(english).sort());
    for (const [key, text] of Object.entries(texts)) {
      expect(placeholders(text)).toEqual(placeholders(english[key as keyof typeof english]));
    }
  }
});

test("every problem of the engine has a text", () => {
  const variants = /pub enum Code \{([^}]*)\}/.exec(problem)![1]!;
  const names = [...variants.matchAll(/^ {4}(\w+),$/gm)].map((match) => match[1]!);
  expect(names.length).toBeGreaterThan(10);
  for (const name of names) {
    const code = name.replace(/(?<!^)[A-Z]/g, (letter) => `_${letter}`).toLowerCase();
    expect(LANGUAGES["en"]).toHaveProperty([`problem.${code}`]);
  }
});

test("the language follows the choice, then the system, then English", () => {
  expect(chooseLanguage("ru", ["en-US"])).toBe("ru");
  expect(chooseLanguage(null, ["xx", "ru-RU"])).toBe("ru");
  expect(chooseLanguage("constructor", ["xx"])).toBe("en");
  expect(t("found", { count: 2 })).toBe("Found: 2");
  expect(describe("from_the_future")).toBe(t("problem.other"));
});

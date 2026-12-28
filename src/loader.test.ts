import { expect, test } from "vitest";
import logo from "../brand/logo.svg?raw";
import { closing, CLOSING, ringColor, waiting } from "./loader";

const address = (text: string) => `data:image/svg+xml;base64,${btoa(text)}`;
const LOGO = { open: 0, share: 1 };

test("it starts as the logo", () => {
  expect(waiting(0)).toMatchObject({ ...LOGO, turns: 0 });
});

test("the halves go into the middle first, and to their far ends in the next lap", () => {
  const laps = [0, 1, 2, 3].map((lap) => waiting(1.05 + 2.4 * (lap + 0.3)));
  expect(laps.map(({ isNear }) => isNear)).toEqual([true, false, true, false]);
  for (const { share } of laps) expect(share).toBeLessThan(0.5);
});

test("nothing jumps", () => {
  for (let time = 0; time < 12; time += 0.01) {
    const [before, after] = [waiting(time), waiting(time + 0.01)];
    expect(Math.abs(after.turns - before.turns)).toBeLessThan(0.03);
    expect(Math.abs(after.open - before.open)).toBeLessThan(0.06);
    expect(Math.abs(after.share - before.share)).toBeLessThan(0.04);
    // The side changes only while the halves are whole.
    if (before.isNear !== after.isNear) expect(before.share).toBeGreaterThan(0.99);
  }
});

test("it closes to the upright logo from any moment", () => {
  for (let time = 0; time < 12; time += 0.05) {
    const from = waiting(time);
    expect(closing(from, 0)).toEqual(from);
    const end = closing(from, CLOSING);
    expect(end).toMatchObject(LOGO);
    expect(Math.abs(end.turns - Math.round(end.turns))).toBeLessThan(1e-9);
  }
});

test("only our own logo has it", () => {
  expect(ringColor(address(logo))).toBe("#b88c48");
  expect(ringColor(address('<svg><path fill="#ffffff" d="M0 0Z"/></svg>'))).toBeNull();
  expect(ringColor("data:image/png;base64,AAAA")).toBeNull();
  expect(ringColor(null)).toBeNull();
});

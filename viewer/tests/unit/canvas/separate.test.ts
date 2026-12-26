import { describe, expect, it } from "vitest";
import { separate } from "../../../src/lib/canvas/separate";

describe("room for names", () => {
  // Three names of 120 pixels in a row, forty apart, and a node without one.
  const places = new Map([
    ["a", { x: 0, y: 0 }],
    ["b", { x: 40, y: 5 }],
    ["c", { x: 80, y: 0 }],
    ["far", { x: 600, y: 400 }],
  ]);
  const names = (id: string) => ({ radius: 8, near: 0, far: id === "far" ? 0 : 120 });

  it("moves names apart, and nothing else", () => {
    const after = separate(places, names);
    const all = ["a", "b", "c"].map((id) => after.get(id) ?? { x: 0, y: 0 });
    for (const [index, a] of all.entries()) {
      for (const b of all.slice(index + 1)) {
        expect(Math.abs(a.x - b.x) >= 119 || Math.abs(a.y - b.y) >= 39).toBe(true);
      }
    }
    expect(after.get("far")).toBe(places.get("far"));
    expect(separate(after, names)).toEqual(after);
  });

  it("moves what is new before what was there, and never what was put by hand", () => {
    const state = (id: string) => (id === "c" ? "fixed" : id === "b" ? "placed" : "new");
    const after = separate(places, names, state);
    const shift = (id: string) =>
      Math.hypot((after.get(id)?.x ?? 0) - (places.get(id)?.x ?? 0), (after.get(id)?.y ?? 0) - (places.get(id)?.y ?? 0));
    expect(after.get("c")).toBe(places.get("c"));
    expect(shift("b")).toBeLessThan(shift("a"));
  });
});

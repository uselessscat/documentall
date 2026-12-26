import { describe, expect, it } from "vitest";
import { widthsOfNames } from "../../../src/lib/canvas/names";

const node = (id: string, x: number, y: number, first = false) => ({ id, x, y, radius: 8, width: 100, first });

describe("names of the graph", () => {
  // Two nodes side by side, nearer than their names are wide, and one apart.
  const nodes = [node("a", 0, 0), node("b", 60, 0), node("far", 0, 300)];

  it("cuts a name where another one begins, and less from nearer", () => {
    const widths = widthsOfNames(nodes, 1);
    expect(widths.get("far")).toBe(100);
    const [a = 0, b = 0] = [widths.get("a"), widths.get("b")];
    expect(a).toBeLessThan(100);
    expect(a / 2 + b / 2).toBeLessThanOrEqual(60);
    // In the units of the drawing, a whole name takes half from twice as near.
    expect(widthsOfNames(nodes, 2).get("a")).toBe(50);
  });

  it("leaves something of every name, and more to the first ones", () => {
    const crowd = Array.from({ length: 9 }, (_, i) => node(`n${i}`, 36 * (i % 3), 36 * Math.floor(i / 3), i === 4));
    crowd.sort((a, b) => Number(b.first) - Number(a.first));
    for (const zoom of [0.3, 1]) {
      const widths = widthsOfNames(crowd, zoom);
      for (const { id } of crowd) expect(widths.get(id), id).toBeGreaterThanOrEqual(14);
      expect(widths.get("n4")).toBeGreaterThan(widths.get("n0") ?? 0);
    }
  });

  it("does not go over other symbols when there is room to avoid them", () => {
    expect(widthsOfNames([node("a", 0, 0), node("b", 30, 16)], 1).get("a")).toBe(44);
  });
});

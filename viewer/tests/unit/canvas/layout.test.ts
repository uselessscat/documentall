import { describe, expect, it } from "vitest";
import { forceLayout, liveForces, planLayout, type Link } from "../../../src/lib/canvas/force-layout";
import { Layout, type Drawing, type Port } from "../../../src/lib/canvas/layout";
import { layoutRun, type Places } from "../../../src/lib/canvas/layout-run";

const links = Array.from({ length: 40 }, (_, i): Link => [i < 20 ? "a" : "b", `n${i}`]);
const ids = [...new Set(links.flat())];
const radii = new Map(ids.map((id) => [id, 8]));

/** A worker that only goes on when told to, with a clock that each look moves by `tick`. */
function bench(tick: number) {
  const queue: (() => void)[] = [];
  const answers: Places[] = [];
  let clock = 0;
  const port: Port = { postMessage: () => {}, onmessage: null, terminate: () => {} };
  const take = layoutRun(
    (places) => {
      answers.push(places);
      port.onmessage?.({ data: places } as MessageEvent<Places>);
    },
    (next) => queue.push(next),
    () => (clock += tick),
  );
  port.postMessage = take;
  const turn = () => {
    const next = queue.shift();
    next?.();
    return next !== undefined;
  };
  return { port, answers, turn };
}
const drawing = (over: Partial<Drawing> = {}): Drawing => {
  const { start, heat, held } = planLayout(ids, links, { radii });
  return { places: start, links, radii, fixed: held, focus: null, heat, live: false, ...over };
};

describe("layout off the page", () => {
  it("ends where the same forces do on the page", () => {
    const { port, turn } = bench(0.01);
    let last = new Map<string, { x: number; y: number }>();
    const layout = new Layout(port, (places) => (last = places));
    layout.start(drawing());
    while (turn());
    expect(layout.running).toBe(false);
    const expected = forceLayout(ids, links, { radii });
    for (const [id, { x, y }] of expected) {
      expect(last.get(id)?.x, id).toBeCloseTo(x, 0);
      expect(last.get(id)?.y, id).toBeCloseTo(y, 0);
    }
  });

  it("tells how it goes when it takes long, and listens meanwhile", () => {
    const { port, answers, turn } = bench(20);
    const layout = new Layout(port, () => {});
    layout.start(drawing());
    for (let turns = 0; turns < 30; turns += 1) turn();
    expect(answers.length).toBeGreaterThan(1);
    expect(answers.every(({ done }) => !done)).toBe(true);
    layout.stop();
    const told = answers.length;
    while (turn());
    expect(answers).toHaveLength(told);
  });

  it("leaves a node where the hand has it, also in the middle of a layout", () => {
    const { port, turn } = bench(5);
    let last = new Map<string, { x: number; y: number }>();
    const layout = new Layout(port, (places) => (last = places));
    layout.start(drawing());
    turn();
    layout.hold("a", { x: 500, y: -300 });
    for (let turns = 0; turns < 20; turns += 1) turn();
    expect(last.get("a")).toEqual({ x: 500, y: -300 });
    layout.release();
    for (let turns = 0; turns < 5000 && turn(); turns += 1);
    expect(layout.running).toBe(false);
    expect(last.get("a")).toEqual({ x: 500, y: -300 });
  });

  it("follows a node that gets another name meanwhile", () => {
    const { port, turn } = bench(5);
    let last = new Map<string, { x: number; y: number }>();
    const layout = new Layout(port, (places) => (last = places));
    layout.start(drawing());
    layout.rename(new Map([["a", "renamed"]]));
    layout.hold("renamed", { x: 40, y: 50 });
    for (let turns = 0; turns < 20; turns += 1) turn();
    expect(last.has("a")).toBe(false);
    expect(last.get("renamed")).toEqual({ x: 40, y: 50 });
  });

  it("does not listen to an earlier run", () => {
    const { port } = bench(1);
    let heard = 0;
    const layout = new Layout(port, () => (heard += 1));
    layout.start(drawing());
    layout.start(drawing());
    port.onmessage?.({
      data: { run: 1, places: new Float32Array(2 * ids.length), done: true },
    } as MessageEvent<Places>);
    expect(heard).toBe(0);
    expect(layout.running).toBe(true);
  });

  it("is of no harm when there is no worker", () => {
    const layout = new Layout(null, () => {
      throw new Error("nobody to answer");
    });
    layout.start(drawing());
    layout.hold("a", { x: 0, y: 0 });
    layout.release();
    layout.stop();
    layout.end();
    expect(layout.running).toBe(false);
  });

  it("only looks at the groups that are near", () => {
    // Every node has two links, so each one is a group.
    const chain = (size: number) => {
      const names = Array.from({ length: size }, (_, i) => `n${i}`);
      const joined = names.map((id, i): Link => [id, names[(i + 1) % size]!]);
      const side = Math.ceil(Math.sqrt(size));
      const places = new Map(names.map((id, i) => [id, { x: 60 * (i % side), y: 60 * Math.floor(i / side) }]));
      const forces = liveForces(places, joined, { heat: 0.3 });
      forces.advance(2);
      let best = Infinity;
      for (let turn = 0; turn < 5; turn += 1) {
        const start = performance.now();
        forces.advance(2);
        best = Math.min(best, performance.now() - start);
      }
      return best;
    };
    // Six times the nodes: 36 times the work if each looked at all the others.
    expect(chain(6000) / chain(1000)).toBeLessThan(18);
  });
});

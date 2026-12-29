import type Sigma from "sigma";
import { expect, go, test } from "./support/dall";
import {
  card,
  drag,
  drawn,
  FR,
  inked,
  inSight,
  lines,
  node,
  point,
  press,
  still,
  symbol,
  zoomOf,
} from "./support/page";

const apart = (a: { x: number; y: number }, b: { x: number; y: number }) => Math.hypot(a.x - b.x, a.y - b.y);

test("the graph opens with the left button, removes with the right one and can be rearranged", async ({
  page,
  library,
}) => {
  await page.goto(await library.view());
  await go(page, "#/n/FR-07");
  await expect(symbol(page, "ADR-CARD-2")).toBeVisible();
  await still(page);
  // Dropping a node leaves it there and does not open it.
  const from = await node(page, "ADR-CARD-2");
  await drag(page, "ADR-CARD-2", 40, 30);
  await page.mouse.up();
  await still(page);
  const to = await node(page, "ADR-CARD-2");
  expect(Math.hypot(to.x - from.x - 40, to.y - from.y - 30)).toBeLessThan(8);
  await expect(card(page, "ADR-CARD-2")).toHaveCount(0);

  await press(page, "ADR-CARD-2");
  await expect(card(page, "ADR-CARD-2")).toBeVisible();
  await press(page, "ADR-CARD-2", "right");
  await expect(card(page, "ADR-CARD-2")).toHaveCount(0);
  await expect(symbol(page, "ADR-CARD-2")).toHaveCount(0);
  // The right button does the same on a box.
  await page.locator('.box[data-key$="n:AC-LOAN-1"]').click({ button: "right" });
  await expect(symbol(page, "AC-LOAN-1")).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Restore closed (2)" })).toBeVisible();
});

test("the selected and hovered nodes stay above the rest with a readable label", async ({ page, library }) => {
  await page.goto(await library.view());
  for (const [hash, selected, hovered] of [
    ["#/n/FR-07", "FR-07", "ADR-CARD-2"],
    ["#/view/trace?from=OBL-07&depth=2", "OBL-07", "ADR-CARD-2"],
  ] as const) {
    await go(page, hash);
    await page.mouse.move(5, 5);
    await still(page);
    expect(await node(page, selected)).toMatchObject({ depth: "focus", label: selected });
    await point(page, hovered);
    expect(await node(page, hovered)).toMatchObject({ depth: "pointed", label: hovered });
  }
});

test("a prose mention is a dashed relation in the graph, the legend, the card and the table", async ({
  page,
  library,
}) => {
  library.apply([
    {
      op: "set",
      id: "FR-07",
      field: "statement",
      value: {
        kind: "prose",
        value: "The system must check the library card before lending a book.\n\nSee @OBL-07.\n",
      },
    },
  ]);
  await page.goto(await library.view());
  await go(page, "#/n/FR-07");
  const outgoing = card(page, "FR-07").getByTestId("outgoing");
  await expect(outgoing).toContainText("mention");
  await expect(outgoing.getByRole("link", { name: "OBL-07", exact: true })).toBeVisible();
  const legend = page.getByRole("list", { name: "Legend" });
  const mention = legend.getByRole("button", { name: "mention", exact: true });
  await expect(mention).toBeVisible();
  await expect(mention.locator("svg")).toHaveAttribute("stroke-dasharray", "5 3");
  await still(page);
  const edges = await page.locator(".graph-stage").evaluate((stage) => {
    const { sigma } = stage as unknown as {
      sigma: { getGraph: () => { mapEdges: (fn: (key: string, look: Record<string, unknown>) => unknown) => unknown } };
    };
    return sigma.getGraph().mapEdges((key, look) => ({ key, gap: look["gap"] as string })) as {
      key: string;
      gap: string;
    }[];
  });
  const mentionEdge = edges.find((edge) => edge.key.includes('"mention"'));
  expect(mentionEdge?.gap).toMatch(/00$/);

  await go(page, "#/view/table?q=FR-07");
  await page.getByRole("button", { name: "Links of FR-07", exact: true }).click();
  await expect(
    page.getByRole("region", { name: "Nodes" }).getByRole("rowheader", { name: "mention → OBL-07", exact: true }),
  ).toBeVisible();
});

test("lines are seen on screen: whole when one contains the other, and with dashes when it refers to it", async ({
  page,
  library,
}) => {
  await page.goto(await library.view());
  await go(page, "#/view/trace?from=OBL-07&depth=2");
  await page.mouse.move(5, 5);
  await still(page);
  // Away from the symbols and from the names below them.
  const whole = await inked(page, "LEGAL-LOAN", "OBL-07", 0.25, 0.5);
  expect(whole.length).toBeGreaterThan(10);
  // A gap in it leaves less than this, and the line itself always more.
  const GAP = 170;
  expect(Math.min(...whole)).toBeGreaterThan(GAP);
  const dashed = await inked(page, "ADR-CARD-2", "OBL-07", 0.25, 0.7);
  expect(Math.max(...dashed)).toBeGreaterThan(GAP);
  expect(Math.min(...dashed)).toBeLessThan(GAP);
});

test("lines go below the nodes of both sides, except those of the path over what is outside it", async ({
  page,
  library,
}) => {
  await page.goto(await library.view());
  await go(page, "#/view/trace?from=OBL-07&depth=2&to=ADR-CARD-2");
  await expect.poll(async () => (await node(page, "ADR-CARD-1")).strength).toBe(0.15);
  await page.mouse.move(5, 5);
  await still(page);
  // From below, as the renderer paints them.
  const layers = await page.locator(".graph-stage").evaluate((stage) => {
    const { sigma } = stage as unknown as { sigma: { getPrimitives: () => { depthLayers: string[] } } };
    return [...sigma.getPrimitives().depthLayers];
  });
  const height = (depth: string) => layers.indexOf(depth);
  const nodes = await drawn(page);
  const edges = await lines(page);
  const path = edges.filter(({ opacity }) => opacity > 0.15);
  expect(path).toHaveLength(1);
  for (const [id, { depth }] of Object.entries(nodes)) {
    const inside = ["OBL-07", "ADR-CARD-2"].includes(id);
    for (const edge of edges) {
      const over = path.includes(edge) && !inside;
      expect(height(edge.depth) > height(depth), `${edge.key} over ${id}`).toBe(over);
    }
  }
  // The boxes are elements, with their lines before them.
  await expect(page.locator('.box[data-key$="n:FR-07"]')).toHaveCSS("opacity", "0.76");
});

test("relation names appear in the legend without labels on the graph edges", async ({ page, library }) => {
  await page.goto(await library.view());
  for (const address of ["#/n/FR-07", "#/view/trace?from=FR-07&depth=2"]) {
    await go(page, address);
    await expect.poll(async () => (await lines(page)).length).toBeGreaterThan(0);
    await expect(page.getByRole("list", { name: "Legend" })).toContainText("derives from");
    expect((await lines(page)).filter(({ label }) => label)).toEqual([]);
  }
});

test("the legend dims all but what is chosen in it", async ({ page, library }) => {
  await page.goto(await library.view());
  await go(page, "#/view/trace?from=OBL-07&depth=2");
  await still(page);
  const legend = page.getByRole("list", { name: "Legend" });
  const full = async () =>
    Object.entries(await drawn(page))
      .flatMap(([id, { strength }]) => (strength === 1 ? [id] : []))
      .sort();
  const litLines = async () => (await lines(page)).filter(({ opacity }) => opacity === 1).length;
  const press = (name: string) => legend.getByRole("button", { name, exact: true }).click();
  // Names are cut again a moment after everything stops.
  await page.waitForTimeout(300);
  const before = await drawn(page);

  await press("Architecture decision");
  await expect.poll(full).toEqual(["ADR-CARD-1", "ADR-CARD-2"]);
  expect(await litLines()).toBe(0);
  expect((await node(page, "OBL-07")).strength).toBe(0.15);
  // Another one adds to it, with the nodes that its lines join.
  await press("satisfies");
  await expect.poll(full).toEqual(["ADR-CARD-1", "ADR-CARD-2", "OBL-07"]);
  expect(await litLines()).toBe(1);
  await expect(legend.getByRole("button", { pressed: true })).toHaveCount(2);
  await press("Architecture decision");
  await expect.poll(full).toEqual(["ADR-CARD-2", "OBL-07"]);
  await press("satisfies");
  // Everything is as it was, and nothing has moved.
  await expect.poll(() => drawn(page)).toEqual(before);
});

test("long names are cut, and read whole under the pointer", async ({ page, library }) => {
  await page.goto(await library.view());
  await expect(symbol(page, FR)).toBeVisible();
  const long = "A requirement with a name that nobody would read from afar";
  library.apply([{ op: "rename", id: "ADR-CARD-2", new_id: long.replaceAll(" ", "-") }]);
  await go(page, "#/n/FR-07");
  const id = long.replaceAll(" ", "-");
  await expect(symbol(page, id)).toHaveText(id);
  await page.mouse.move(5, 5);
  await still(page);
  expect((await node(page, id)).label).toMatch(/^A-requirement.*…$/);
  await point(page, id);
  expect((await node(page, id)).label).toBe(id);
});

test("every node has its name, which does not change while the graph is being arranged", async ({ page, library }) => {
  await page.goto(await library.view());
  await expect(symbol(page, FR)).toBeVisible();
  await still(page);
  await page.waitForTimeout(300);
  const names = async () => Object.values(await drawn(page)).map(({ label }) => label);
  const before = await names();
  expect(before.length).toBeGreaterThan(10);
  expect(before).not.toContain("");
  await page.locator(".map").getByRole("button", { name: "Rearrange" }).click();
  for (let look = 0; look < 5; look += 1) {
    await page.waitForTimeout(50);
    expect(await names()).toEqual(before);
  }
  await still(page);
  // From afar they get smaller with the drawing, with the same letters.
  const zoomOut = page.locator(".map").getByRole("button", { name: "Zoom Out" });
  for (let times = 0; times < 2; times += 1) await zoomOut.click();
  await page.waitForTimeout(600);
  const far = await names();
  for (let times = 0; times < 2; times += 1) await zoomOut.click();
  await page.waitForTimeout(600);
  expect(await names()).toEqual(far);
});

test("rearranging does not move the camera", async ({ page, library }) => {
  await page.goto(await library.view());
  await go(page, "#/view/trace?from=OBL-07&depth=2");
  await still(page);
  await page.locator(".map").getByRole("button", { name: "Zoom In" }).click();
  await still(page);
  await page.waitForTimeout(300);
  const camera = () =>
    page.locator(".graph-stage").evaluate((stage) => {
      const { sigma } = stage as unknown as { sigma: Sigma };
      const { x, y } = sigma.graphToViewport({ x: 0, y: 0 });
      // From the middle: the legend may leave less room for the graph.
      const [left, top] = [x - stage.clientWidth / 2, y - stage.clientHeight / 2];
      return [left, top, sigma.getCamera().getState().ratio].map((value) => Math.round(value * 100));
    });
  const before = await camera();
  await page.locator(".map").getByRole("button", { name: "Rearrange" }).click();
  await page.waitForTimeout(300);
  await still(page);
  expect(await camera()).toEqual(before);
  for (const depth of ["1", "3"]) {
    await page.getByRole("spinbutton", { name: "Depth" }).fill(depth);
    await page.keyboard.press("Tab");
    await page.waitForTimeout(700);
    await still(page);
    expect(await camera(), depth).toEqual(before);
  }
  await page.locator(".map").getByRole("button", { name: "Fit View" }).click();
  await expect.poll(camera).not.toEqual(before);
});

test("the graph moves smoothly to its new arrangement", async ({ page, library }) => {
  await page.goto(await library.view());
  await go(page, "#/n/FR-07");
  await expect(symbol(page, "FR-07")).toBeVisible();
  await still(page);
  // Largest jump of any node that stays, between two frames of the change.
  const jump = await page.evaluate(async () => {
    interface Drawing {
      mapNodes: <T>(read: (id: string, look: { x: number; y: number }) => T) => T[];
    }
    const { sigma } = document.querySelector(".graph-stage") as unknown as { sigma: { getGraph: () => Drawing } };
    const places = () => new Map(sigma.getGraph().mapNodes((id, { x, y }) => [id, { x, y }] as const));
    location.hash = "#/n/ADR-CARD-2";
    let before = places();
    let largest = 0;
    const start = performance.now();
    while (performance.now() - start < 1200) {
      await new Promise(requestAnimationFrame);
      const now = places();
      for (const [id, { x, y }] of now) {
        const old = before.get(id);
        if (old) largest = Math.max(largest, Math.hypot(x - old.x, y - old.y));
      }
      before = now;
    }
    return largest;
  });
  expect(jump).toBeGreaterThan(0);
  expect(jump).toBeLessThan(60);
});

test("the graph is rearranged only on request", async ({ page, library }) => {
  await page.goto(await library.view());
  await go(page, "#/n/FR-07");
  await still(page);
  const place = async (id: string) => (await node(page, id)).place;
  const ids = ["AC-LOAN-1", "AC-LOAN-2", "BOOK-LOAN"];
  const pair = ["ADR-CARD-2", "FR-07"] as const;
  const distance = async () => apart(await place(pair[0]), await place(pair[1]));
  // What opens pushes the rest to have its own space.
  await go(page, "#/n/ADR-CARD-2");
  await expect(symbol(page, "OBL-07")).toBeVisible();
  await still(page);
  const before = await Promise.all(ids.map(place));
  const linked = await distance();
  await go(page, "#/n/FR-07");
  await page.waitForTimeout(300);
  await still(page);
  const after = await Promise.all(ids.map(place));
  // Refocusing draws its relations closer without rearranging the rest.
  expect(await distance()).toBeLessThan(linked - 5);
  for (const [index, from] of before.entries()) expect(apart(from, after[index]!)).toBeLessThan(30);
  // Two linked nodes, taken apart by hand, stay there until it is asked for.
  const take = async (id: string, awayFrom: string) => {
    await still(page);
    const [a, b] = [await node(page, id), await node(page, awayFrom)];
    const scale = 90 / apart(a, b);
    await drag(page, id, (a.x - b.x) * scale, (a.y - b.y) * scale);
    await page.mouse.up();
  };
  await take(pair[0], pair[1]);
  await take(pair[1], pair[0]);
  const dropped = await Promise.all(pair.map(place));
  const gap = await distance();
  await page.waitForTimeout(3000);
  expect(await Promise.all(pair.map(place))).toEqual(dropped);
  await page.locator(".map").getByRole("button", { name: "Rearrange" }).click();
  await expect.poll(distance).toBeLessThan(gap - 60);
});

test("a dragged node takes its group along while the rest makes way", async ({ page, library }) => {
  await page.goto(await library.view());
  await go(page, "#/n/FR-07");
  await still(page);
  const before = await drawn(page);
  await drag(page, "FR-07", 200, 160);
  await page.waitForTimeout(500);
  // The button is still down: this is not what happens when dropping it.
  const during = await drawn(page);
  const way = (id: string) => {
    const [a, b] = [before[id], during[id]];
    if (!a || !b) throw new Error(`${id} is not in the graph`);
    return { x: b.place.x - a.place.x, y: b.place.y - a.place.y };
  };
  const led = way("FR-07");
  for (const id of ["AC-LOAN-1", "AC-LOAN-2"]) {
    const { x, y } = way(id);
    expect((x * led.x + y * led.y) / Math.hypot(led.x, led.y), id).toBeGreaterThan(0.5 * Math.hypot(led.x, led.y));
  }
  await page.mouse.up();
});

test("a node can be moved whatever the layout is doing", async ({ page, library }) => {
  await page.goto(await library.view());
  await go(page, "#/n/FR-07");
  await still(page);
  // It has just begun to arrange everything, for a second or two.
  await page.locator(".map").getByRole("button", { name: "Rearrange" }).click();
  const pointer = await drag(page, "ADR-CARD-2", 90, 70);
  // In the hand, and nowhere else, while the others go on.
  const hand = await node(page, "ADR-CARD-2");
  expect(apart(hand, pointer)).toBeLessThan(15);
  const others = JSON.stringify((await node(page, "AC-LOAN-1")).place);
  for (let look = 0; look < 5; look += 1) {
    await page.waitForTimeout(60);
    expect(apart(await node(page, "ADR-CARD-2"), hand)).toBeLessThan(0.01);
  }
  expect(JSON.stringify((await node(page, "AC-LOAN-1")).place)).not.toBe(others);
  await page.mouse.up();
  const { place } = await node(page, "ADR-CARD-2");
  await still(page);
  expect((await node(page, "ADR-CARD-2")).place).toEqual(place);
});

test("the graph is of use without its layout", async ({ page, library }) => {
  await page.addInitScript(() => {
    window.Worker = class {
      constructor() {
        throw new Error("no workers here");
      }
    } as unknown as typeof Worker;
  });
  await page.goto(await library.view());
  await go(page, "#/n/FR-07");
  await still(page);
  const before = await drawn(page);
  const places = Object.values(before).map(({ place }) => `${place.x} ${place.y}`);
  expect(new Set(places).size).toBe(places.length);
  await drag(page, "ADR-CARD-2", 60, 40);
  await page.mouse.up();
  await still(page);
  const after = await drawn(page);
  expect(apart(after["ADR-CARD-2"]!, before["ADR-CARD-2"]!)).toBeGreaterThan(50);
  expect(after["AC-LOAN-1"]!.place).toEqual(before["AC-LOAN-1"]!.place);
  // Pressed where it was just dropped, without moving the pointer.
  await page.mouse.down();
  await page.mouse.up();
  await expect(card(page, "ADR-CARD-2")).toBeVisible();
});

test("a node renamed on disk stays where it was in the graph", async ({ page, library }) => {
  await page.goto(await library.view());
  // By its neighbor, and as the start of a trace.
  for (const [hash, from, to] of [
    ["#/n/FR-07", "AC-LOAN-1", "AC-LOAN-9"],
    ["#/view/trace?from=FR-07", "FR-07", "FR-08"],
  ] as const) {
    await go(page, hash);
    await still(page);
    // Pinned by hand, somewhere no layout would choose.
    await drag(page, from, 70, 90);
    await page.mouse.up();
    const { place } = await node(page, from);
    library.apply([{ op: "rename", id: from, new_id: to }]);
    await expect(symbol(page, to)).toBeVisible({ timeout: 4000 });
    await still(page);
    expect((await node(page, to)).place).toEqual(place);
  }
});

test("visiting a node puts it in the middle, and only Explore zooms to its links", async ({ page, library }) => {
  await page.goto(await library.view());
  await expect(symbol(page, FR)).toBeVisible();
  await still(page);
  expect(await inSight(page, FR)).toBe(true);
  /** Distance from the symbol to the middle of the graph. */
  const off = async (id: string) => {
    const area = await page.locator(".graph-stage").boundingBox();
    if (!area) throw new Error("no graph");
    return apart(await node(page, id), { x: area.x + area.width / 2, y: area.y + area.height / 2 });
  };
  await go(page, "#/n/FR-07");
  await expect.poll(() => off("FR-07")).toBeLessThan(12);
  await press(page, "ADR-CARD-2");
  await expect.poll(() => off("ADR-CARD-2")).toBeLessThan(12);
  await still(page);
  for (const id of ["FR-07", "OBL-07"]) expect(await inSight(page, id), id).toBe(true);
  // Lost after zooming in, another click brings it all back.
  const near = await zoomOf(page);
  await page.locator(".map").getByRole("button", { name: "Zoom In" }).click();
  await expect.poll(() => zoomOf(page)).toBeGreaterThan(near);
  await press(page, "ADR-CARD-2");
  await expect.poll(async () => Math.abs((await zoomOf(page)) - near)).toBeLessThan(0.01);

  await go(page, "#/view/trace?from=OBL-07&depth=2");
  await page.waitForTimeout(300);
  await still(page);
  const before = await zoomOf(page);
  await press(page, "FR-07");
  await expect.poll(() => off("FR-07")).toBeLessThan(12);
  await still(page);
  expect(await zoomOf(page)).toBeCloseTo(before, 3);
});

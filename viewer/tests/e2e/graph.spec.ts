import { expect, go, test } from "./support/dall";
import { card, symbol } from "./support/page";

test("the graph opens with the left button, removes with the right one and can be rearranged", async ({ page, library }) => {
  await page.goto(await library.view());
  await go(page, "#/n/FR-07");
  await expect(symbol(page, "ADR-CARD-2")).toBeVisible();
  await page.waitForTimeout(700);
  const center = async (id: string) => {
    const box = await symbol(page, id).boundingBox();
    if (!box) throw new Error(`${id} is not visible`);
    return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
  };
  // Dropping a node leaves it there and does not open it.
  const from = await center("ADR-CARD-2");
  await page.mouse.move(from.x, from.y);
  await page.mouse.down();
  // The first step only tells a drag from a click, so steps are short.
  await page.mouse.move(from.x + 40, from.y + 30, { steps: 20 });
  await page.mouse.up();
  await page.waitForTimeout(700);
  const to = await center("ADR-CARD-2");
  expect(Math.hypot(to.x - from.x - 40, to.y - from.y - 30)).toBeLessThan(8);
  await expect(card(page, "ADR-CARD-2")).toHaveCount(0);

  await symbol(page, "ADR-CARD-2").click();
  await expect(card(page, "ADR-CARD-2")).toBeVisible();
  await page.waitForTimeout(700);
  await symbol(page, "ADR-CARD-2").click({ button: "right" });
  await expect(card(page, "ADR-CARD-2")).toHaveCount(0);
  await expect(symbol(page, "ADR-CARD-2")).toHaveCount(0);
  // The right button does the same on a box.
  await page.locator('.box[data-key$="n:AC-LOAN-1"]').click({ button: "right" });
  await expect(symbol(page, "AC-LOAN-1")).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Restore closed (2)" })).toBeVisible();
});

test("the selected and hovered nodes stay above the rest with a readable label", async ({ page, library }) => {
  await page.goto(await library.view());
  const opaque = (locator: ReturnType<typeof symbol>) =>
    expect(locator.locator(".graph-label")).not.toHaveCSS("background-color", "rgba(0, 0, 0, 0)");
  for (const [hash, selectedId, hoveredId] of [
    ["#/n/FR-07", "FR-07", "ADR-CARD-2"],
    ["#/view/trace?from=OBL-07&depth=2", "OBL-07", "ADR-CARD-2"],
  ] as const) {
    await go(page, hash);
    const selected = symbol(page, selectedId);
    await expect(selected.locator(".graph-node")).toHaveClass(/focus/);
    await expect(selected).toHaveCSS("z-index", "1");
    await opaque(selected);
    const hovered = symbol(page, hoveredId);
    await hovered.hover();
    await expect(hovered).toHaveCSS("z-index", "2");
    await opaque(hovered);
  }
});

test("the graph moves smoothly to its new arrangement", async ({ page, library }) => {
  await page.goto(await library.view());
  await go(page, "#/n/FR-07");
  await expect(symbol(page, "FR-07")).toBeVisible();
  await page.waitForTimeout(800);
  // Largest jump of any node that stays, between two frames of the change.
  const jump = await page.evaluate(async () => {
    const places = () =>
      new Map(
        [...document.querySelectorAll<HTMLElement>(".graph .svelte-flow__node")].map((node) => {
          const { x, y } = new DOMMatrix(getComputedStyle(node).transform).transformPoint();
          return [node.dataset["id"] ?? "", { x, y }] as const;
        }),
      );
    location.hash = "#/n/ADR-CARD-2";
    let before = places();
    let largest = 0;
    const start = performance.now();
    while (performance.now() - start < 900) {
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
  await expect(symbol(page, "FR-07")).toBeVisible();
  await page.waitForTimeout(800);
  const place = (id: string) => symbol(page, id).evaluate((node) => (node as HTMLElement).style.transform);
  const point = (transform: string) => {
    const match = /translate\(([-\d.]+)px, ([-\d.]+)px\)/.exec(transform);
    return { x: Number(match?.[1] ?? Number.NaN), y: Number(match?.[2] ?? Number.NaN) };
  };
  const shift = (from: string[], to: string[]) =>
    Math.max(
      ...from.map((value, index) => {
        const [a, b] = [point(value), point(to[index] ?? "")];
        return Math.hypot(a.x - b.x, a.y - b.y);
      }),
    );
  const ids = ["AC-LOAN-1", "AC-LOAN-2", "BOOK-LOAN"];
  // What opens pushes the rest to have its own space.
  await go(page, "#/n/ADR-CARD-2");
  await expect(symbol(page, "OBL-07")).toBeVisible();
  await page.waitForTimeout(800);
  const before = await Promise.all(ids.map(place));
  await go(page, "#/n/FR-07");
  await page.waitForTimeout(800);
  const after = await Promise.all(ids.map(place));
  // Going back brings nothing new: at most, it makes room for a name.
  expect(shift(before, after)).toBeLessThan(30);
  // Put by hand, it stays there until it is asked for.
  const box = await symbol(page, "ADR-CARD-2").boundingBox();
  if (!box) throw new Error("ADR-CARD-2 is not visible");
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(box.x + 160, box.y + 120, { steps: 10 });
  await page.mouse.up();
  const dropped = await place("ADR-CARD-2");
  await page.waitForTimeout(3000);
  expect(await place("ADR-CARD-2")).toEqual(dropped);
  await page.locator(".map").getByRole("button", { name: "Rearrange" }).click();
  await expect.poll(async () => shift([dropped], [await place("ADR-CARD-2")])).toBeGreaterThan(30);
});

test("a dragged node takes its group along while the rest makes way", async ({ page, library }) => {
  await page.goto(await library.view());
  await go(page, "#/n/FR-07");
  await expect(symbol(page, "FR-07")).toBeVisible();
  await page.waitForTimeout(800);
  const places = () =>
    page.evaluate(() =>
      Object.fromEntries(
        [...document.querySelectorAll<HTMLElement>(".graph .svelte-flow__node")].map((node) => {
          const { x, y } = new DOMMatrix(getComputedStyle(node).transform).transformPoint();
          return [node.dataset["id"] ?? "", { x, y }];
        }),
      ),
    );
  const before = await places();
  const box = await symbol(page, "FR-07").boundingBox();
  if (!box) throw new Error("FR-07 is not visible");
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(box.x + 200, box.y + 160, { steps: 20 });
  await page.waitForTimeout(500);
  // The button is still down: this is not what happens when dropping it.
  const during = await places();
  const way = (id: string) => {
    const [a, b] = [before[id], during[id]];
    if (!a || !b) throw new Error(`${id} is not in the graph`);
    return { x: b.x - a.x, y: b.y - a.y };
  };
  const led = way("FR-07");
  for (const id of ["AC-LOAN-1", "AC-LOAN-2"]) {
    const { x, y } = way(id);
    expect((x * led.x + y * led.y) / Math.hypot(led.x, led.y), id).toBeGreaterThan(0.5 * Math.hypot(led.x, led.y));
  }
  await page.mouse.up();
});

test("a node renamed on disk stays where it was in the graph", async ({ page, library }) => {
  await page.goto(await library.view());
  const place = (id: string) => symbol(page, id).evaluate((node) => (node as HTMLElement).style.transform);
  // By its neighbor, and as the start of a trace.
  for (const [hash, from, to] of [
    ["#/n/FR-07", "AC-LOAN-1", "AC-LOAN-9"],
    ["#/view/trace?from=FR-07", "FR-07", "FR-08"],
  ] as const) {
    await go(page, hash);
    await expect(symbol(page, from)).toBeVisible();
    await page.waitForTimeout(800);
    const box = await symbol(page, from).boundingBox();
    if (!box) throw new Error("no symbol");
    // Pinned by hand, somewhere no layout would choose.
    await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
    await page.mouse.down();
    await page.mouse.move(box.x + 70, box.y + 90, { steps: 5 });
    await page.mouse.up();
    const before = await place(from);
    library.apply([{ op: "rename", id: from, new_id: to }]);
    await expect(symbol(page, to)).toBeVisible({ timeout: 4000 });
    await page.waitForTimeout(800);
    expect(await place(to)).toEqual(before);
  }
});

test("visiting a node puts it in the middle, and only Explore zooms to its links", async ({ page, library }) => {
  await page.goto(await library.view());
  const zoom = () =>
    page.locator(".graph .svelte-flow__viewport").evaluate((node) => new DOMMatrix(getComputedStyle(node).transform).a);
  /** Distance from the symbol to the middle of the graph. */
  const off = async (id: string) => {
    const [area, box] = await Promise.all([
      page.locator(".graph .svelte-flow").boundingBox(),
      symbol(page, id).locator(".graph-node").boundingBox(),
    ]);
    if (!area || !box) throw new Error(`${id} is not visible`);
    return Math.hypot(area.x + area.width / 2 - box.x - box.width / 2, area.y + area.height / 2 - box.y - box.height / 2);
  };
  await go(page, "#/n/FR-07");
  await expect.poll(() => off("FR-07")).toBeLessThan(12);
  await symbol(page, "ADR-CARD-2").click();
  await expect.poll(() => off("ADR-CARD-2")).toBeLessThan(12);
  await page.waitForTimeout(700);
  // All of them, but for the rounding of positions that are not whole pixels.
  for (const id of ["FR-07", "OBL-07"]) await expect(symbol(page, id)).toBeInViewport({ ratio: 0.999 });
  // Also the names that are always there.
  await expect(page.locator(".graph-label", { hasText: "Architecture decision" })).toBeInViewport({ ratio: 0.99 });
  // Lost after zooming in, another click brings it all back.
  const near = await zoom();
  await page.locator(".map .svelte-flow__controls-zoomin").click();
  await expect.poll(zoom).toBeGreaterThan(near);
  await page.waitForTimeout(300);
  await symbol(page, "ADR-CARD-2").click();
  await expect.poll(async () => Math.abs((await zoom()) - near)).toBeLessThan(0.01);

  await go(page, "#/view/trace?from=OBL-07&depth=2");
  await page.waitForTimeout(700);
  const before = await zoom();
  await symbol(page, "FR-07").click();
  await expect.poll(() => off("FR-07")).toBeLessThan(12);
  await page.waitForTimeout(700);
  expect(await zoom()).toBeCloseTo(before, 3);
});

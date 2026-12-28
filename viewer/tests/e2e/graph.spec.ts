import { expect, go, test } from "./support/dall";
import { card, FR, symbol } from "./support/page";

test("the graph opens with the left button, removes with the right one and can be rearranged", async ({ page, library }) => {
  await page.goto(await library.view());
  await go(page, "#/n/FR-07");
  await expect(symbol(page, "ADR-CARD-2")).toBeVisible();
  await page.waitForTimeout(700);
  // Relations leave and arrive at the middle of each symbol.
  const offCenter = await page.locator(".graph .svelte-flow__node").evaluateAll((nodes) =>
    Math.max(
      ...nodes.flatMap((node) => {
        const symbol = node.querySelector(".graph-node svg")?.getBoundingClientRect();
        if (!symbol) return [];
        const [x, y] = [symbol.left + symbol.width / 2, symbol.top + symbol.height / 2];
        return [...node.querySelectorAll(".svelte-flow__handle")].map((handle) => {
          const box = handle.getBoundingClientRect();
          return Math.hypot(box.left + box.width / 2 - x, box.top + box.height / 2 - y);
        });
      }),
    ),
  );
  expect(offCenter).toBeLessThan(0.05);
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
    await expect(selected).toHaveCSS("z-index", "3");
    await opaque(selected);
    const hovered = symbol(page, hoveredId);
    await hovered.hover();
    await expect(hovered).toHaveCSS("z-index", "4");
    await opaque(hovered);
  }
});

test("lines go below the nodes of both sides, except those of the path over what is outside it", async ({ page, library }) => {
  await page.goto(await library.view());
  await go(page, "#/view/trace?from=OBL-07&depth=2&to=ADR-CARD-2");
  await expect(symbol(page, "ADR-CARD-1").locator(".graph-node")).toHaveCSS("--shown", "0.15");
  await expect(page.locator('.box[data-key$="n:FR-07"]')).toHaveCSS("opacity", "0.76");
  await page.mouse.move(5, 5);
  await page.waitForTimeout(1300);
  const middles = await page.locator(".graph .svelte-flow__node, .boxes .svelte-flow__node").evaluateAll((nodes) =>
    nodes.flatMap((node) => {
      const pane = node.closest(".svelte-flow")?.getBoundingClientRect();
      if (!pane) return [];
      const side = node.closest(".graph") ? "graph" : "boxes";
      const { left, right, top, bottom, width, height } = node.getBoundingClientRect();
      // A symbol is narrower than its square: only its middle is all inside.
      const [dx, dy] = side === "graph" ? [width / 2 - 2, height / 2 - 2] : [4, 4];
      const [x, y] = [Math.ceil(Math.max(left + dx, pane.left)), Math.ceil(Math.max(top + dy, pane.top))];
      const clip = { x, y, width: Math.floor(Math.min(right - dx, pane.right)) - x, height: Math.floor(Math.min(bottom - dy, pane.bottom)) - y };
      // What is out of sight cannot be looked at.
      return clip.width > 0 && clip.height > 0 ? [{ name: `${side} ${node.getAttribute("data-id")}`, clip }] : [];
    }),
  );
  const names = middles.map(({ name }) => name).join("\n");
  expect(names).toContain("graph ADR-CARD-1");
  expect(names).toMatch(/boxes .*n:FR-07/);
  const look = async () => {
    const shots: string[] = [];
    for (const { clip } of middles) shots.push((await page.screenshot({ clip })).toString("base64"));
    return shots;
  };
  // One line as thick as to be behind everything.
  const thicken = (line: string) =>
    page.locator(`${line} >> nth=0`).evaluate((wrapper) => {
      const path = document.createElementNS("http://www.w3.org/2000/svg", "path");
      path.setAttribute("d", "M-5000 0H5000");
      path.setAttribute("stroke", "red");
      path.setAttribute("stroke-width", "10000");
      wrapper.append(path);
    });
  const before = await look();
  await thicken(".graph .svelte-flow__edge-wrapper:not(:has(.lit))");
  await thicken(".boxes .svelte-flow__edge-wrapper");
  const after = await look();
  for (const [index, { name }] of middles.entries()) expect(after[index] === before[index], name).toBe(true);
  await thicken(".graph .svelte-flow__edge-wrapper:has(.lit)");
  const over = await look();
  const inside = /^boxes|^graph (OBL-07|ADR-CARD-2)$/;
  for (const [index, { name }] of middles.entries()) expect(over[index] === before[index], name).toBe(inside.test(name));
});

test("relation names appear in the legend without labels on the graph edges", async ({ page, library }) => {
  await page.goto(await library.view());
  const map = page.locator(".map");
  for (const address of ["#/n/FR-07", "#/view/trace?from=FR-07&depth=2"]) {
    await go(page, address);
    await expect(map.locator(".graph-edge").first()).toBeVisible();
    await expect(page.getByRole("list", { name: "Legend" })).toContainText("derives from");
    await expect(map.locator(".graph-edge text")).toHaveCount(0);
  }
});

test("names are cut to the room they have, and read whole under the pointer, over everything", async ({ page, library }) => {
  await page.goto(await library.view());
  await go(page, "#/n/FR-07");
  await expect(symbol(page, "FR-07")).toBeVisible();
  await page.waitForTimeout(1300);
  // From as near as a visit goes, all of them may fit.
  for (let press = 0; press < 3; press += 1) await page.locator(".map").getByRole("button", { name: "Zoom Out" }).click();
  await page.waitForTimeout(400);
  const names = await page.locator(".graph .graph-label").evaluateAll((labels) =>
    labels.map((label) => {
      const { left, right, top, bottom } = label.getBoundingClientRect();
      const id = label.closest<HTMLElement>(".svelte-flow__node")?.dataset["id"] ?? "";
      return { id, cut: label.scrollWidth > label.clientWidth + 1, left, right, top, bottom };
    }),
  );
  for (const [index, a] of names.entries()) {
    expect(a.right - a.left, a.id).toBeGreaterThan(8);
    for (const b of names.slice(index + 1)) {
      const over = Math.min(a.right, b.right) - Math.max(a.left, b.left) > 1 && Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top) > 1;
      expect(over, `${a.id} and ${b.id}`).toBe(false);
    }
  }
  expect(names.find(({ id }) => id === "FR-07")?.cut).toBe(false);
  const cut = names.find((name) => name.cut);
  if (!cut) throw new Error("Every name fits: nothing to point at");
  const label = symbol(page, cut.id).locator(".graph-label");
  await symbol(page, cut.id).locator(".graph-node").hover();
  await expect.poll(() => label.evaluate((element) => element.scrollWidth <= element.clientWidth + 1)).toBe(true);
  const above = await label.evaluate((element) => {
    const { left, right, top, bottom } = element.getBoundingClientRect();
    return [0.1, 0.5, 0.9].every((part) =>
      element.contains(document.elementFromPoint(left + (right - left) * part, (top + bottom) / 2)),
    );
  });
  expect(above).toBe(true);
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
  const pair = ["ADR-CARD-2", "FR-07"];
  const distance = async () => shift([await place("ADR-CARD-2")], [await place("FR-07")]);
  // What opens pushes the rest to have its own space.
  await go(page, "#/n/ADR-CARD-2");
  await expect(symbol(page, "OBL-07")).toBeVisible();
  await page.waitForTimeout(1500);
  const before = await Promise.all(ids.map(place));
  const linked = await distance();
  await go(page, "#/n/FR-07");
  await page.waitForTimeout(1500);
  const after = await Promise.all(ids.map(place));
  // Refocusing draws its relations closer without rearranging the rest.
  expect(await distance()).toBeLessThan(linked - 5);
  expect(shift(before, after)).toBeLessThan(30);
  // Two linked nodes, taken apart by hand, stay there until it is asked for.
  const take = async (id: string, awayFrom: string) => {
    // What the last one pushed has to be still, or the pointer misses it.
    await expect
      .poll(async () => {
        const before = await place(id);
        await page.waitForTimeout(100);
        return (await place(id)) === before;
      })
      .toBe(true);
    const [box, other] = await Promise.all([symbol(page, id).boundingBox(), symbol(page, awayFrom).boundingBox()]);
    if (!box || !other) throw new Error("The two linked nodes must be visible");
    const x = box.x + box.width / 2;
    const y = box.y + box.height / 2;
    const dx = x - other.x - other.width / 2;
    const dy = y - other.y - other.height / 2;
    const scale = 90 / Math.hypot(dx, dy);
    await page.mouse.move(x, y);
    await page.mouse.down();
    await page.mouse.move(x + dx * scale, y + dy * scale, { steps: 10 });
    await page.mouse.up();
  };
  await take("ADR-CARD-2", "FR-07");
  await take("FR-07", "ADR-CARD-2");
  const dropped = await Promise.all(pair.map(place));
  const apart = await distance();
  await page.waitForTimeout(3000);
  expect(await Promise.all(pair.map(place))).toEqual(dropped);
  await page.locator(".map").getByRole("button", { name: "Rearrange" }).click();
  await expect.poll(distance).toBeLessThan(apart - 60);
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
  await expect(symbol(page, FR)).toBeInViewport();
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
  // Also the names of what was opened.
  for (const id of ["FR-07", "ADR-CARD-2"]) {
    await expect(symbol(page, id).locator(".graph-label")).toBeInViewport({ ratio: 0.99 });
  }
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

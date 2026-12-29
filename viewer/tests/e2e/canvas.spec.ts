import { expect, go, test } from "./support/dall";
import { at, card, FR, node, press, still, zoomOf } from "./support/page";

test("text can be selected and copied", async ({ page, context, library }) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  const pasted = () => page.evaluate(() => navigator.clipboard.readText());
  await page.goto(await library.view());
  await go(page, "#/n/FR-07");
  const fr = card(page, "FR-07");
  await expect(fr).toBeVisible();
  await page.waitForTimeout(700);
  for (const target of [fr.locator(".bar .id"), fr.locator("h2"), fr.locator(".prose p").first()]) {
    const box = await target.boundingBox();
    if (!box) throw new Error("nothing to select");
    await page.mouse.move(box.x + 1, box.y + 9);
    await page.mouse.down();
    await page.mouse.move(box.x + 40, box.y + 9, { steps: 4 });
    await page.mouse.up();
    const selected = await page.evaluate(() => getSelection()?.toString() ?? "");
    expect(selected.length).toBeGreaterThan(2);
    expect(await target.innerText()).toContain(selected);
  }
  await fr.getByRole("button", { name: "Copy ID FR-07" }).click();
  expect(await pasted()).toBe("FR-07");
  await fr.getByRole("button", { name: "Copy statement" }).click();
  expect(await pasted()).toBe(await page.evaluate(() => navigator.clipboard.readText()));
  expect((await pasted()).length).toBeGreaterThan(20);
  await fr.getByRole("button", { name: "Copy card as Markdown" }).click();
  expect(await pasted()).toMatch(/^# FR-07\n\n\*\*/);

  const identity = fr.getByRole("group", { name: "Identity" });
  await identity.locator("summary").click();
  await identity.getByRole("button", { name: "Copy nid" }).click();
  expect(await pasted()).toMatch(/^n_/);
  await identity.getByRole("button", { name: "Copy hash" }).click();
  expect(await pasted()).toMatch(/^h1_/);
  await identity.getByRole("button", { name: "Copy source" }).click();
  expect(await pasted()).toMatch(/^requirements\/FR-07\.dall bytes \d+–\d+$/);
});

test("a prose field is read over all the space of the cards", async ({ page, context, library }) => {
  await context.route("https://example.com/**", (route) => route.fulfill({ body: "elsewhere" }));
  const statement = { kind: "string", value: "See @OBL-07, @FR-07 and https://example.com/x." };
  library.apply([{ op: "set", id: "FR-07", field: "statement", value: statement }]);
  await page.goto(await library.view());
  await go(page, "#/n/FR-07");
  const fr = card(page, "FR-07");
  const expand = fr.getByRole("button", { name: "Expand statement" });
  const reader = page.getByRole("dialog", { name: "FR-07: statement" });
  await expect(expand).toHaveCount(1);
  await expect(fr.getByRole("button", { name: "Expand priority" })).toHaveCount(0);

  await expand.click();
  await expect(reader).toBeVisible();
  const [area, covered] = await Promise.all([page.locator(".boxes").boundingBox(), reader.boundingBox()]);
  if (!area || !covered) throw new Error("nothing to measure");
  expect(Math.abs(area.width - covered.width)).toBeLessThan(3);
  expect(Math.abs(area.height - covered.height)).toBeLessThan(3);
  await reader.getByRole("button", { name: "Close statement" }).click();
  await expect(reader).toHaveCount(0);
  await expect(expand).toBeFocused();

  await expand.click();
  await page.keyboard.press("Escape");
  await expect(reader).toHaveCount(0);

  // Links out open another tab and leave the text where it was.
  await expand.click();
  const popup = page.waitForEvent("popup");
  await reader.getByRole("link", { name: "https://example.com/x" }).click();
  expect((await popup).url()).toBe("https://example.com/x");
  await expect(reader).toBeVisible();

  // A link to the card behind it shows that card; another one, its own.
  await reader.getByRole("link", { name: "@FR-07" }).click();
  await expect(reader).toHaveCount(0);
  await expand.click();
  await reader.getByRole("link", { name: "@OBL-07" }).click();
  await expect(reader).toHaveCount(0);
  await expect(card(page, "OBL-07")).toBeVisible();

  // So does the graph.
  await go(page, "#/n/FR-07");
  await expand.click();
  await expect(reader).toBeVisible();
  await press(page, "OBL-07");
  await expect(reader).toHaveCount(0);
});

test("cards can be resized and dragging has momentum", async ({ page, library }) => {
  await page.goto(await library.view());
  await go(page, "#/n/FR-07");
  const box = page.locator(".box.open");
  await expect(box).toBeVisible();
  await page.waitForTimeout(700);
  const size = async () => {
    const rect = await box.boundingBox();
    if (!rect) throw new Error("no card");
    return rect;
  };
  const before = await size();
  const handle = await box.locator(".resize.corner").boundingBox();
  if (!handle) throw new Error("no handle");
  await page.mouse.move(handle.x + 8, handle.y + 8);
  await page.mouse.down();
  await page.mouse.move(handle.x + 88, handle.y - 92, { steps: 5 });
  await page.mouse.up();
  const after = await size();
  expect(Math.abs(after.width - before.width - 80)).toBeLessThan(3);
  expect(Math.abs(after.height - before.height + 100)).toBeLessThan(3);
  // The size survives folding.
  await page.getByRole("button", { name: "Fold FR-07" }).click();
  await page.locator(".box.current .face").click();
  await expect.poll(async () => Math.round((await size()).width)).toBe(Math.round(after.width));
  await page.locator(".boxes").getByRole("button", { name: "Rearrange" }).click();
  await expect.poll(async () => Math.round((await size()).width)).toBe(Math.round(before.width));

  const pane = await page.locator(".boxes").boundingBox();
  if (!pane) throw new Error("no pane");
  const [x, y] = [pane.x + pane.width - 30, pane.y + pane.height - 40];
  // On a busy machine the last move may come late, which is not a quick drag:
  // it is tried again.
  await expect(async () => {
    await page.waitForTimeout(700);
    const start = await size();
    await page.mouse.move(x, y);
    await page.mouse.down();
    for (let step = 1; step <= 6; step += 1) {
      await page.mouse.move(x, y - step * 15);
      await page.waitForTimeout(12);
    }
    await page.mouse.up();
    // The drag is of 90 pixels: the rest is momentum.
    await expect.poll(async () => (await size()).y, { timeout: 2000 }).toBeLessThan(start.y - 90 - 40);
  }).toPass({ timeout: 20_000 });
});

test("both sides have the same controls and share the space as wanted", async ({ page, library }) => {
  await page.goto(await library.view());
  for (const view of ["explore", "trace"]) {
    await go(page, `#/view/${view}`);
    for (const side of ["Boxes", "Graph"]) {
      const area = page.getByRole("region", { name: side, exact: true });
      for (const name of ["Zoom In", "Zoom Out", "Fit View", "Locate", "Rearrange"]) {
        await expect(area.getByRole("button", { name, exact: true })).toHaveCount(1);
      }
    }
  }
  const divider = page.getByRole("separator");
  const width = async () => (await page.locator(".map").boundingBox())?.width ?? 0;
  const before = await width();
  const box = await divider.boundingBox();
  if (!box) throw new Error("no divider");
  await page.mouse.move(box.x + box.width / 2, box.y + 200);
  await page.mouse.down();
  await page.mouse.move(box.x - 250, box.y + 200, { steps: 4 });
  await page.mouse.up();
  expect(await width()).toBeGreaterThan(before + 200);
  await page.reload();
  await expect.poll(width).toBeGreaterThan(before + 200);
  await divider.dblclick();
  await expect.poll(async () => Math.abs((await width()) - before)).toBeLessThan(3);
});

test("the boxes move and zoom like a canvas, without opening anything", async ({ page, library }) => {
  const long = Array.from({ length: 40 }, (_, line) => `Paragraph ${line}.`).join("\n\n");
  library.apply([{ op: "set", id: "FR-07", field: "statement", value: { kind: "prose", value: long } }]);
  await page.goto(await library.view());
  const type = at(page, FR);
  const rect = async () => {
    const box = await type.boundingBox();
    if (!box) throw new Error("the box is not visible");
    return box;
  };
  const start = await rect();
  // Dragging from a box moves the canvas, not the box, and is not a click.
  await page.mouse.move(start.x + 40, start.y + 20);
  await page.mouse.down();
  await page.mouse.move(start.x + 190, start.y + 70, { steps: 5 });
  // Holding still before letting go leaves no momentum.
  await page.waitForTimeout(150);
  await page.mouse.up();
  const moved = await rect();
  expect([moved.x - start.x, moved.y - start.y]).toEqual([150, 50]);
  await expect(page.locator(".box.open")).toHaveCount(0);
  const first = await page.locator(".box").first().boundingBox();
  expect(first?.x).toBe(moved.x);

  // The wheel zooms around the pointer.
  await page.mouse.move(moved.x, moved.y);
  await page.waitForTimeout(100);
  await page.mouse.wheel(0, -100);
  await expect.poll(async () => (await rect()).width).toBeGreaterThan(moved.width);
  expect(Math.abs((await rect()).x - moved.x)).toBeLessThan(2);

  // A click still opens, and the new card is brought into view.
  await go(page, "#/n/FR-07");
  await expect(card(page, "FR-07")).toBeInViewport({ ratio: 0.9 });
  const before = await card(page, "FR-07").boundingBox();
  if (!before) throw new Error("the card is not visible");
  // Inside a card the wheel scrolls it.
  await page.mouse.move(before.x + 200, before.y + before.height - 60);
  await page.mouse.wheel(0, 200);
  await expect.poll(() => card(page, "FR-07").evaluate((element) => element.scrollTop)).toBeGreaterThan(0);
});

test("zooming the boxes never moves the camera to focus the open card", async ({ page, library }) => {
  const long = Array.from({ length: 40 }, (_, line) => `Paragraph ${line}.`).join("\n\n");
  library.apply([{ op: "set", id: "FR-07", field: "statement", value: { kind: "prose", value: long } }]);
  await page.goto(await library.view());
  await go(page, "#/n/FR-07");
  const box = card(page, "FR-07");
  await expect(box).toBeInViewport({ ratio: 0.9 });
  await page.waitForTimeout(700);

  const viewport = page.locator(".boxes .svelte-flow__viewport");
  const area = await page.locator(".boxes .svelte-flow").boundingBox();
  if (!area) throw new Error("no boxes area");
  const zoomOf = async () => {
    const style = await viewport.getAttribute("style");
    const match = style?.match(/scale\(([-\d.]+)\)/);
    if (!match) throw new Error(`no zoom in ${style}`);
    return Number(match[1]);
  };
  /** Where a point of a card must be after zooming around `point`, by the new zoom. */
  const expectZoomedAbout = async (point: { x: number; y: number }, zoom: () => Promise<void>) => {
    const before = await box.boundingBox();
    if (!before) throw new Error("no open card");
    const oldZoom = await zoomOf();
    await zoom();
    await expect.poll(zoomOf).toBeGreaterThan(oldZoom);
    await page.waitForTimeout(900);
    const after = await box.boundingBox();
    if (!after) throw new Error("no open card");
    const ratio = (await zoomOf()) / oldZoom;
    expect(Math.abs(after.x - (point.x + (before.x - point.x) * ratio))).toBeLessThan(3);
    expect(Math.abs(after.y - (point.y + (before.y - point.y) * ratio))).toBeLessThan(3);
  };

  const pointer = { x: area.x + area.width - 50, y: area.y + 200 };
  await page.mouse.move(pointer.x, pointer.y);
  await expectZoomedAbout(pointer, async () => {
    await page.mouse.wheel(0, -200);
  });
  const middle = { x: area.x + area.width / 2, y: area.y + area.height / 2 };
  await expectZoomedAbout(middle, async () => {
    await page.locator(".boxes .svelte-flow__controls-zoomin").click();
  });
});

test("Fit View shows every box in the boxes canvas", async ({ page, library }) => {
  const long = Array.from({ length: 40 }, (_, line) => `Paragraph ${line}.`).join("\n\n");
  library.apply([{ op: "set", id: "FR-07", field: "statement", value: { kind: "prose", value: long } }]);
  await page.goto(await library.view());
  await go(page, "#/n/FR-07");
  const boxes = page.locator(".boxes");
  const area = await boxes.boundingBox();
  if (!area) throw new Error("no boxes area");
  await expect(card(page, "FR-07")).toBeVisible();
  await page.waitForTimeout(700);
  await boxes.getByRole("button", { name: "Zoom In", exact: true }).click();
  await boxes.getByRole("button", { name: "Zoom In", exact: true }).click();
  await page.waitForTimeout(700);
  await boxes.getByRole("button", { name: "Fit View", exact: true }).click();
  const outside = async () => {
    const rects = await boxes.locator(".box").evaluateAll((all) =>
      all.map((element) => {
        const rect = element.getBoundingClientRect();
        return { x: rect.x, y: rect.y, right: rect.right, bottom: rect.bottom };
      }),
    );
    return rects.filter(
      (rect) =>
        rect.x < area.x || rect.y < area.y || rect.right > area.x + area.width || rect.bottom > area.y + area.height,
    ).length;
  };
  await expect.poll(outside).toBe(0);
  expect(await boxes.locator(".box").count()).toBeGreaterThan(10);

  // With only a few boxes, Fit View stops at zoom 1 instead of growing larger.
  await page.getByRole("button", { name: "Start over" }).click();
  await page.getByRole("searchbox", { name: "Filter" }).fill("AC-LOAN");
  const show = page.getByRole("group", { name: "Show" });
  await show.getByRole("button", { name: "Types" }).click();
  await show.getByRole("button", { name: "Folders" }).click();
  await expect(boxes.locator(".box")).toHaveCount(3);
  await page.waitForTimeout(700);
  const zoom = async () => {
    const style = await boxes.locator(".svelte-flow__viewport").getAttribute("style");
    return Number(style?.match(/scale\(([\d.]+)\)/)?.[1]);
  };
  await boxes.getByRole("button", { name: "Zoom In", exact: true }).click();
  await expect.poll(zoom).toBeGreaterThan(1.05);
  await boxes.getByRole("button", { name: "Fit View", exact: true }).click();
  await expect.poll(zoom).toBeLessThanOrEqual(1);
  await expect.poll(outside).toBe(0);
});

test("Locate centers the selected element on both canvases, framing its graph circle", async ({ page, library }) => {
  const long = Array.from({ length: 40 }, (_, line) => `Paragraph ${line}.`).join("\n\n");
  library.apply([{ op: "set", id: "FR-07", field: "statement", value: { kind: "prose", value: long } }]);
  await page.goto(await library.view());
  await go(page, "#/n/FR-07");
  const open = card(page, "FR-07");
  await expect(open).toBeInViewport({ ratio: 0.9 });
  await page.waitForTimeout(700);

  const boxes = page.locator(".boxes");
  const boxArea = await boxes.boundingBox();
  if (!boxArea) throw new Error("no boxes area");
  await boxes.getByRole("button", { name: "Zoom In", exact: true }).click();
  await boxes.getByRole("button", { name: "Zoom In", exact: true }).click();
  await boxes.getByRole("button", { name: "Locate", exact: true }).click();
  const centeredIn = async (selector: string, area: { x: number; y: number; width: number; height: number }) => {
    const place = await page.locator(selector).boundingBox();
    if (!place) return Infinity;
    return (
      Math.abs(place.x + place.width / 2 - (area.x + area.width / 2)) +
      Math.abs(place.y + place.height / 2 - (area.y + area.height / 2))
    );
  };
  await expect.poll(() => centeredIn(".box.open", boxArea)).toBeLessThan(4);
  await expect.poll(async () => Math.round((await boxes.locator(".box.open").boundingBox())?.width ?? 0)).toBe(544);

  const map = page.locator(".map");
  const mapArea = await map.boundingBox();
  if (!mapArea) throw new Error("no graph area");
  await still(page);
  await page.mouse.move(mapArea.x + mapArea.width - 30, mapArea.y + 30);
  await page.mouse.wheel(0, -200);
  await expect.poll(() => zoomOf(page)).toBeGreaterThan(1.05);
  await expect
    .poll(async () => {
      const { x, y } = await node(page, "FR-07");
      return Math.hypot(x - (mapArea.x + mapArea.width / 2), y - (mapArea.y + mapArea.height / 2));
    })
    .toBeGreaterThan(20);
  await map.getByRole("button", { name: "Locate", exact: true }).click();
  await still(page);
  await expect
    .poll(async () => {
      const { x, y } = await node(page, "FR-07");
      return Math.hypot(x - (mapArea.x + mapArea.width / 2), y - (mapArea.y + mapArea.height / 2));
    })
    .toBeLessThan(12);
  const located = await zoomOf(page);
  expect(located).toBeGreaterThan(1.2);
  expect(located).toBeLessThanOrEqual(1.5);
});

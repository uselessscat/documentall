import { expect, go, test } from "./support/dall";
import { at, card, FR } from "./support/page";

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
  expect(await pasted()).toMatch(/^# FR-07 Require a library card\n\n\*\*/);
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

  await page.waitForTimeout(700);
  const pane = await page.locator(".boxes").boundingBox();
  if (!pane) throw new Error("no pane");
  const y = pane.y + pane.height - 40;
  const start = await size();
  await page.mouse.move(pane.x + pane.width - 30, y);
  await page.mouse.down();
  for (let step = 1; step <= 6; step += 1) {
    await page.mouse.move(pane.x + pane.width - 30, y - step * 15);
    await page.waitForTimeout(12);
  }
  await page.mouse.up();
  const released = await size();
  await expect.poll(async () => (await size()).y).toBeLessThan(released.y - 40);
  expect(released.y).toBeLessThan(start.y);
});

test("both sides have the same controls and share the space as wanted", async ({ page, library }) => {
  await page.goto(await library.view());
  for (const view of ["explore", "trace"]) {
    await go(page, `#/view/${view}`);
    for (const side of [".boxes", ".map"]) {
      await expect(page.locator(`${side} .svelte-flow__controls-button`)).toHaveCount(4);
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

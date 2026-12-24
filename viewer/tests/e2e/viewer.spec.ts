import { join } from "node:path";
import { pathToFileURL } from "node:url";
import type { Page } from "@playwright/test";
import { expect, go, test } from "./dall";

const FILE = "requirements/FR-07.dall";
const FR = "t:library::fr";
const AC = `${FR}/t:_std::docs::ac`;
const at = (page: Page, key: string) => page.locator(`.box[data-key="${key}"]`);
const layer = (page: Page, name: string) => page.getByRole("group", { name: "Show" }).getByRole("button", { name });
const card = (page: Page, id: string) => page.locator(`[data-testid=node-card][data-id="${id}"]`);

test("opens types, instances and references as connected boxes", async ({ page, library }) => {
  const methods = new Set<string>();
  page.on("request", (request) => methods.add(request.method()));
  await page.goto(await library.view("--as-of", "2026-12-24"));
  await expect(page.getByTestId("provenance")).toContainText("2026-12-24");
  // Nothing is open at first, on either side.
  await expect(page.locator(".box.open")).toHaveCount(0);
  await expect(symbol(page, "FR-07")).toHaveCount(0);
  await expect(at(page, FR)).toContainText("Functional requirement");
  await at(page, FR).locator(".face").click();
  // A type opens as a node does: its card, and what it holds next to it.
  await expect(card(page, FR).locator(".fields").first()).toContainText("prose · required");
  await expect(at(page, AC)).toBeVisible();
  await expect(symbol(page, "FR-07")).toBeVisible();
  await page.locator('.box[data-key="t:library::fr/n:FR-07"] .face').click();
  await expect(card(page, "FR-07")).toContainText("Require a library card");
  await expect(page.getByRole("button", { name: "Edit fields" })).toHaveCount(0);

  await card(page, "FR-07").getByTestId("outgoing").getByRole("link", { name: "BOOK-LOAN" }).click();
  await expect(card(page, "BOOK-LOAN")).toBeVisible();
  await expect(page.locator(".box.current")).toHaveAttribute("data-key", "t:library::fr/n:FR-07/n:BOOK-LOAN");
  // The previous card stays open, faded one step while nothing points at it.
  await page.mouse.move(5, 5);
  await expect(page.locator('.box.open[data-fade="1"]').filter({ has: card(page, "FR-07") })).toContainText("Require a library card");
  await expect(page.locator('.box.open[data-fade="1"]').filter({ has: card(page, "FR-07") })).toHaveCSS("opacity", "0.88");
  await page.goBack();
  await expect(page.locator(".box.current")).toHaveAttribute("data-key", "t:library::fr/n:FR-07");
  expect([...methods]).toEqual(["GET"]);
});

test("selecting a faded card again brings it back to life", async ({ page, library }) => {
  // Wide enough to see both cards.
  await page.setViewportSize({ width: 2200, height: 950 });
  await page.goto(await library.view());
  const box = (id: string) => page.locator(".box.open").filter({ has: card(page, id) });
  const alive = async (id: string, other: string) => {
    await page.mouse.move(5, 5);
    await expect(box(id)).toHaveClass(/current/);
    await expect(box(id)).toHaveCSS("opacity", "1");
    await expect(symbol(page, id).locator(".graph-node")).toHaveCSS("opacity", "1");
    await expect(box(other)).toHaveCSS("opacity", "0.88");
  };
  await go(page, "#/n/FR-07");
  await expect(card(page, "FR-07")).toBeVisible();
  await go(page, "#/n/ADR-CARD-2");
  await alive("ADR-CARD-2", "FR-07");
  // What FR-07 brought was never opened: it does not fade with it.
  await expect(symbol(page, "AC-LOAN-1").locator(".graph-node")).toHaveCSS("opacity", "1");
  // On the card itself, in the graph, and through a link of the other card.
  await card(page, "FR-07").getByRole("heading", { level: 2 }).click();
  await alive("FR-07", "ADR-CARD-2");
  await symbol(page, "ADR-CARD-2").click();
  await alive("ADR-CARD-2", "FR-07");
  await card(page, "ADR-CARD-2").getByRole("link", { name: "FR-07", exact: true }).first().click();
  await alive("FR-07", "ADR-CARD-2");
  await card(page, "ADR-CARD-2").locator(".fields dt").first().click({ position: { x: 5, y: 5 } });
  await alive("ADR-CARD-2", "FR-07");
});

test("searches, folds, closes and restores", async ({ page, library }) => {
  await page.goto(await library.view());
  await expect(page.locator(".box").first()).toBeVisible();
  await page.keyboard.press("Control+k");
  await page.getByRole("combobox", { name: "Go to" }).fill("library card");
  await page.keyboard.press("Enter");
  await expect(card(page, "FR-07")).toBeVisible();
  await expect(symbol(page, "AC-LOAN-1")).toBeVisible();
  await page.getByRole("button", { name: "Fold FR-07" }).click();
  await expect(card(page, "FR-07")).toHaveCount(0);
  await expect(symbol(page, "AC-LOAN-1")).toHaveCount(0);
  await expect(symbol(page, "FR-07")).toBeVisible();
  await page.locator(".box.current .face").click();

  // Closing a box that was never opened also takes it out of the graph.
  await page.getByRole("button", { name: "Close AC-LOAN-1" }).click();
  await expect(symbol(page, "AC-LOAN-1")).toHaveCount(0);
  await page.getByRole("button", { name: "Restore closed (1)" }).click();
  await expect(symbol(page, "AC-LOAN-1")).toBeVisible();
  await page.locator(".box.current").getByRole("button", { name: "Close FR-07" }).click();
  await expect(page.locator(".box.current")).toHaveCount(0);
  await expect(symbol(page, "FR-07")).toHaveCount(0);
  await page.getByRole("button", { name: "Start over" }).click();
  await expect(page.getByRole("button", { name: /Restore closed/ })).toHaveCount(0);
});

const symbol = (page: Page, id: string) => page.locator(`.graph .svelte-flow__node[data-id="${id}"]`);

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

test("every node has one place, and any link or box leads to it", async ({ page, library }) => {
  await page.goto(await library.view());
  await at(page, FR).locator(".face").click();
  await at(page, AC).locator(".face").click();
  await at(page, `${AC}/n:AC-LOAN-1`).locator(".face").click();
  const child = card(page, "AC-LOAN-1");
  // Up to the container: it opens in its own place, not under its child.
  await child.getByRole("navigation").getByRole("link", { name: "FR-07", exact: true }).click();
  await expect(page.locator(".box.current")).toHaveAttribute("data-key", "t:library::fr/n:FR-07");
  // Among its children, the open one is marked and leads back to its card.
  const twin = page.locator('.box.elsewhere[data-key="t:library::fr/n:FR-07/n:AC-LOAN-1"]');
  await twin.locator(".face").click();
  await expect(page.locator(".box.current")).toHaveAttribute("data-key", "t:library::fr/t:_std::docs::ac/n:AC-LOAN-1");
  await expect(child).toBeInViewport({ ratio: 0.5 });
  // Also when it is already the current one and out of sight.
  await page.locator(".boxes .svelte-flow__controls-zoomin").click();
  await page.locator(".boxes .svelte-flow__controls-zoomin").click();
  await page.waitForTimeout(300);
  await twin.locator(".face").dispatchEvent("click");
  await expect(child.locator(".bar")).toBeInViewport({ ratio: 0.9 });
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

test("the graph is rearranged only on request", async ({ page, library }) => {
  await page.goto(await library.view());
  await go(page, "#/n/FR-07");
  await expect(symbol(page, "FR-07")).toBeVisible();
  await page.waitForTimeout(800);
  const place = (id: string) => symbol(page, id).evaluate((node) => (node as HTMLElement).style.transform);
  const ids = ["AC-LOAN-1", "AC-LOAN-2", "BOOK-LOAN"];
  const before = await Promise.all(ids.map(place));
  await go(page, "#/n/ADR-CARD-2");
  await expect(symbol(page, "OBL-07")).toBeVisible();
  await page.waitForTimeout(800);
  expect(await Promise.all(ids.map(place))).toEqual(before);
  await page.locator(".map").getByRole("button", { name: "Rearrange" }).click();
  await page.waitForTimeout(800);
  expect(await Promise.all(ids.map(place))).not.toEqual(before);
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
    const others = ["AC-LOAN-2", "BOOK-LOAN"];
    const before = await Promise.all([from, ...others].map(place));
    library.apply([{ op: "rename", id: from, new_id: to }]);
    await expect(symbol(page, to)).toBeVisible({ timeout: 4000 });
    await page.waitForTimeout(800);
    expect(await Promise.all([to, ...others].map(place))).toEqual(before);
  }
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

test("show more continues the list from its last item", async ({ page, library }) => {
  library.apply(
    Array.from({ length: 45 }, (_, index) => ({
      op: "create",
      type: "_std::docs::ac",
      id: `AC-LOAN-${index + 10}`,
      parent: "FR-07",
      fields: { statement: { kind: "prose", text: `Given ${index}, then more.` } },
    })),
  );
  await page.goto(await library.view());
  await go(page, "#/n/FR-07");
  const boxes = page.locator('.box[data-key^="n:FR-07/n:"]');
  await expect(boxes).toHaveCount(20);
  for (const count of [40, 47]) {
    const last = boxes.last();
    const key = await last.getAttribute("data-key");
    const more = page.locator(".boxes").getByRole("button", { name: /^Show more/ });
    // As with the keyboard: focusing brings it into view.
    await page.getByRole("button", { name: "Close FR-07", exact: true }).focus();
    await more.evaluate((button) => (button as HTMLElement).focus());
    await page.keyboard.press("Shift");
    await more.dispatchEvent("click");
    await expect(boxes).toHaveCount(count);
    await page.waitForTimeout(900);
    const pane = await page.locator(".boxes").boundingBox();
    const place = await at(page, key ?? "").boundingBox();
    if (!pane || !place) throw new Error("nothing to compare");
    expect(Math.abs(place.y - pane.y - 12)).toBeLessThan(4);
  }
  // Folding something else does not move the view either.
  const before = await page.locator(".boxes .svelte-flow__viewport").getAttribute("style");
  await page.getByRole("button", { name: "Close AC-LOAN-54" }).dispatchEvent("click");
  await page.waitForTimeout(700);
  expect(await page.locator(".boxes .svelte-flow__viewport").getAttribute("style")).toBe(before);
});

test("types, nodes and folders can be shown apart, and all open alike", async ({ page, library }) => {
  await page.goto(await library.view());
  const kinds = async () =>
    new Set(await page.locator(".boxes .box").evaluateAll((all) => all.map((box) => (box as HTMLElement).dataset["key"]?.[0])));
  await expect.poll(kinds).toEqual(new Set(["t", "f"]));
  await layer(page, "Types").click();
  await expect.poll(kinds).toEqual(new Set(["f"]));
  // Folders start closed and open one by one, down to the files.
  const lending = "f:processes/f:processes%2Flending";
  const file = `${lending}/f:processes%2Flending%2FBOOK-LOAN.dall`;
  await expect(at(page, lending)).toHaveCount(0);
  await at(page, "f:processes").locator(".face").click();
  await expect(at(page, file)).toHaveCount(0);
  await at(page, lending).locator(".face").click();
  await expect(at(page, file)).toContainText("BOOK-LOAN.dall");
  await expect(card(page, "f:processes%2Flending")).toContainText("8 nodes");
  // A file opens what it defines: nodes, or types.
  await at(page, file).locator(".face").click();
  await expect(at(page, `${file}/n:BOOK-LOAN`)).toBeVisible();
  await at(page, "f:types").locator(".face").dispatchEvent("click");
  await at(page, "f:types/f:types%2Flibrary.dall").locator(".face").dispatchEvent("click");
  await expect(card(page, "f:types%2Flibrary.dall")).toContainText("Types defined here");
  await expect(page).toHaveURL(/#\/n\/f%3A/);
  await layer(page, "Folders").click();
  await expect.poll(kinds).toEqual(new Set(["n"]));
  await expect(at(page, "n:FR-07")).toBeVisible();
  // The last one stays, and the ones that return find everything as it was.
  await layer(page, "Nodes").click();
  await expect.poll(kinds).toEqual(new Set(["n"]));
  await layer(page, "Folders").click();
  await expect(card(page, "f:processes%2Flending")).toBeVisible();
});

test("a filter leaves what it asks for in the first column", async ({ page, library }) => {
  library.apply([{ op: "flag", id: "AC-LOAN-2", flag: "suspicious" }]);
  await page.goto(await library.view());
  await at(page, FR).locator(".face").click();
  await expect(card(page, FR)).toBeVisible();
  const facet = page.locator(".facet").filter({ hasText: "Needs attention" });
  await facet.locator("summary").click();
  await facet.getByRole("checkbox", { name: /flagged/ }).check();
  await expect(page.locator(".boxes .box")).toHaveCount(1);
  await expect(at(page, "n:AC-LOAN-2")).toBeInViewport({ ratio: 1 });
  await expect(page.locator(".graph .svelte-flow__node")).toHaveCount(1);
  await facet.locator("summary").click();
  await at(page, "n:AC-LOAN-2").locator(".face").click();
  await expect(card(page, "AC-LOAN-2")).toBeVisible();
  // Without the filter, what was open is back.
  await page.getByRole("button", { name: "Clear", exact: true }).click();
  await expect(card(page, FR)).toBeVisible();
});

test("the matrix shows which nodes of a type lack a link", async ({ page, library }) => {
  await page.goto(await library.view());
  await go(page, "#/view/matrix");
  await page.getByRole("button", { name: "Architecture decision to Obligation: 1 of 2" }).click();
  const detail = page.getByTestId("links");
  await expect(detail).toContainText("1 Architecture decision without this link");
  await detail.getByRole("link", { name: "ADR-CARD-1" }).click();
  await expect(card(page, "ADR-CARD-1")).toBeVisible();
});

test("traces a path between distant nodes with the same boxes and graph", async ({ page, library }) => {
  await page.goto(await library.view());
  await go(page, "#/view/trace?from=OBL-07&depth=3");
  await page.locator('.box[data-key$="/n:FR-07"] .face').click();
  await expect(page.getByTestId("chain")).toContainText("ADR-CARD-2");
  await expect(card(page, "FR-07")).toBeVisible();
  // Without the node in between there is no path.
  await symbol(page, "ADR-CARD-2").click({ button: "right" });
  await expect(page.locator('.box[data-key*="ADR-CARD-2"]')).toHaveCount(0);
  await page.getByRole("button", { name: "Restore closed (1)" }).click();
  await expect(page.locator('.box[data-key$="n:ADR-CARD-2"]')).toBeVisible();
});

test("a trace fades with distance, shows structure and keeps its links", async ({ page, library }) => {
  await page.goto(await library.view());
  await go(page, "#/view/trace?from=OBL-07&depth=2");
  const box = (id: string) => page.locator(`.box[data-key$="n:${id}"]`);
  await expect(box("ADR-CARD-2")).toHaveCSS("opacity", "0.88");
  await expect(box("FR-07")).toHaveCSS("opacity", "0.76");
  await expect(symbol(page, "FR-07").locator(".graph-node")).toHaveCSS("opacity", "0.76");
  await box("ADR-CARD-2").locator(".face").click();
  // Within reach a link opens the card; further away the trace goes on from it.
  await card(page, "ADR-CARD-2").getByRole("link", { name: "FR-07", exact: true }).first().click();
  await expect(page).toHaveURL(/view\/trace\?.*to=FR-07/);
  await expect(card(page, "FR-07")).toBeVisible();
  await card(page, "FR-07").getByRole("link", { name: "BOOK-LOAN", exact: true }).first().click();
  await expect(page).toHaveURL(/view\/trace\?.*from=BOOK-LOAN/);
  await expect(at(page, "n:BOOK-LOAN")).toBeVisible();
  await page.goBack();
  await expect(at(page, "n:OBL-07")).toBeVisible();
  await expect(card(page, "FR-07")).toBeVisible();

  await layer(page, "Types").click();
  await expect(symbol(page, "t:_std::docs::obligation")).toBeVisible();
  await layer(page, "Nodes").click();
  await expect(at(page, "t:_std::docs::obligation")).toBeVisible();
  await expect(symbol(page, "FR-07")).toHaveCount(0);
  await layer(page, "Nodes").click();
  await page.getByRole("searchbox", { name: "Filter" }).fill("AC-LOAN-1");
  await expect(at(page, "n:AC-LOAN-1")).toHaveCount(0);
  await page.getByRole("spinbutton").fill("3");
  await page.getByRole("spinbutton").press("Enter");
  await expect(at(page, "n:AC-LOAN-1")).toContainText("3 steps away");
});

for (const example of ["library", "demo"] as const) {
  test(`every view of ${example} renders`, async ({ page, library, demo }) => {
    await page.goto(await (example === "library" ? library : demo).view());
    for (const name of ["Explore", "Table", "Traceability", "Matrix", "Coverage"]) {
      await page.getByRole("navigation", { name: "Views" }).getByRole("link", { name }).click();
      await expect(page.getByRole("heading", { level: 1 })).toHaveText(name);
    }
  });
}

test("edits with a preview and writes only on confirmation", async ({ page, library }) => {
  const before = library.read(FILE);
  await page.goto(await library.view("--edit"));
  expect(page.url()).not.toContain("token");
  await go(page, "#/n/FR-07");
  await page.getByRole("button", { name: "Edit fields" }).click();
  await page.getByRole("textbox", { name: "title" }).fill("Require a valid card");
  await page.getByRole("button", { name: "Preview changes" }).click();
  await expect(page.getByTestId("diff")).toContainText('+  title: "Require a valid card"');
  expect(library.read(FILE)).toBe(before);

  await page.getByRole("button", { name: "Write to working tree" }).click();
  await expect(card(page, "FR-07").getByRole("heading", { level: 2 })).toHaveText("Require a valid card");
  expect(library.read(FILE)).toContain('title: "Require a valid card"');

  // Writing never acknowledges; that is a separate, explicit action.
  await expect(card(page, "FR-07")).toContainText("ack stale");
  await page.getByRole("button", { name: "Acknowledge as read" }).click();
  await page.getByRole("button", { name: "Write to working tree" }).click();
  await expect(card(page, "FR-07")).toContainText("ack ok");
  library.run("check", "--strict");
});

test("shows domain errors and writes nothing", async ({ page, library }) => {
  const before = library.read(FILE);
  await page.goto(await library.view("--edit"));
  await go(page, "#/n/FR-07");
  await page.getByRole("button", { name: "Rename" }).click();
  await page.getByLabel("New ID").fill("OBL-07");
  await page.getByRole("button", { name: "Preview rename" }).click();
  await expect(page.getByRole("dialog")).toContainText("rejected");
  await expect(page.getByRole("dialog")).toContainText("E-");
  await expect(page.getByRole("button", { name: "Write to working tree" })).toHaveCount(0);
  expect(library.read(FILE)).toBe(before);
});

test("deletes a node after previewing its subtree and returns to the parent", async ({ page, library }) => {
  const before = library.read(FILE);
  await page.goto(await library.view("--edit"));
  await go(page, "#/n/AC-LOAN-2");
  await page.getByRole("button", { name: "Delete", exact: true }).click();
  await page.getByRole("button", { name: "Preview deletion" }).click();
  await expect(page.getByTestId("diff")).toContainText("-  _std::docs::ac AC-LOAN-2 {");
  expect(library.read(FILE)).toBe(before);
  await page.getByRole("button", { name: "Write to working tree" }).click();
  await expect(card(page, "FR-07")).toHaveAttribute("data-id", "FR-07");
  expect(library.read(FILE)).not.toContain("AC-LOAN-2");
  library.run("check", "--json");
});

test("rejects deleting a node that is still referenced", async ({ page, library }) => {
  const before = library.read(FILE);
  await page.goto(await library.view("--edit"));
  await go(page, "#/n/ADR-CARD-2");
  await page.getByRole("button", { name: "Delete", exact: true }).click();
  await page.getByRole("button", { name: "Preview deletion" }).click();
  await expect(page.getByRole("dialog")).toContainText("rejected");
  await expect(page.getByRole("dialog")).toContainText("E-REF-NOT-FOUND");
  await expect(page.getByRole("button", { name: "Write to working tree" })).toHaveCount(0);
  expect(library.read(FILE)).toBe(before);
});

const title = (page: Page) => page.getByRole("textbox", { name: "title" });
const setField = (field: string, value: { kind: string; text?: string; value?: string }) => [
  { op: "set", id: "FR-07", field, value },
];
const setTitle = (text: string) => setField("title", { kind: "string", text });
const could = setField("priority", { kind: "bare", value: "could" });
const writeButton = (page: Page) => page.getByRole("button", { name: "Write to working tree" });
const retryButton = (page: Page) => page.getByRole("button", { name: "Load current version and retry" });

async function edit(page: Page, text: string): Promise<void> {
  await go(page, "#/n/FR-07");
  await page.getByRole("button", { name: "Edit fields" }).click();
  await title(page).fill(text);
}
/** Leave the page without news from the disk, to act before it notices. */
async function deafen(page: Page): Promise<() => Promise<void>> {
  const held = page.waitForRequest("**/api/model");
  await page.route("**/api/model", () => {});
  await held;
  return () => page.unroute("**/api/model");
}

test("previews again after a conflict and keeps both edits", async ({ page, library }) => {
  await page.goto(await library.view("--edit"));
  await edit(page, "Mine");
  const listen = await deafen(page);
  library.apply(could);
  await page.getByRole("button", { name: "Preview changes" }).click();
  await expect(page.getByRole("dialog")).toContainText("nothing was written");
  await listen();
  await retryButton(page).click();
  await writeButton(page).click();
  await expect(card(page, "FR-07").getByRole("heading", { level: 2 })).toHaveText("Mine");
  expect(library.read(FILE)).toContain("priority: could");
  expect(library.read(FILE)).toContain('title: "Mine"');
});

test("two tabs follow the files, in the state each one is in", async ({ page, context, library }) => {
  const url = await library.view("--edit");
  await page.goto(url);
  const other = await context.newPage();
  await other.goto(url);
  await go(page, "#/n/FR-07");
  await expect(card(page, "FR-07")).toBeVisible();
  await go(other, "#/view/table?q=FR-07&sort=id");
  const row = other.locator("tbody tr").filter({ has: other.getByRole("rowheader", { name: "FR-07", exact: true }) });
  await expect(row).toContainText("Require a library card");
  await page.waitForTimeout(700);
  const place = await page.locator(".boxes .svelte-flow__viewport").getAttribute("style");
  // Unchanged files are answered without a body.
  expect((await page.waitForResponse("**/api/model")).status()).toBe(304);

  library.apply(setTitle("From the CLI"));
  await expect(card(page, "FR-07").getByRole("heading", { level: 2 })).toHaveText("From the CLI", { timeout: 4000 });
  await expect(row).toContainText("From the CLI", { timeout: 4000 });
  expect(other.url()).toContain("#/view/table?q=FR-07&sort=id");
  expect(await page.locator(".boxes .svelte-flow__viewport").getAttribute("style")).toBe(place);

  // A folded card stays folded.
  await page.getByRole("button", { name: "Fold FR-07" }).click();
  library.apply(setTitle("Folded"));
  await expect(row).toContainText("Folded", { timeout: 4000 });
  await expect(page.locator(".box.current")).toContainText("Folded", { timeout: 4000 });
  await expect(card(page, "FR-07")).toHaveCount(0);

  // What one tab writes shows in the other.
  await page.locator(".box.current .face").click();
  await page.getByRole("button", { name: "Edit fields" }).click();
  await title(page).fill("From the other tab");
  await page.getByRole("button", { name: "Preview changes" }).click();
  await writeButton(page).click();
  await expect(row).toContainText("From the other tab", { timeout: 4000 });
});

test("a broken file leaves the last valid model on screen", async ({ page, library }) => {
  await page.goto(await library.view());
  await go(page, "#/n/FR-07");
  await expect(card(page, "FR-07")).toBeVisible();
  const text = library.read(FILE);
  library.write(FILE, "library::fr FR-07 {");
  await expect(page.getByRole("alert")).toContainText(FILE, { timeout: 4000 });
  await expect(page.getByTestId("sync")).toHaveText("problems on disk");
  await expect(card(page, "FR-07")).toContainText("Require a library card");
  library.write(FILE, text);
  await expect(page.getByRole("alert")).toHaveCount(0, { timeout: 4000 });
  await expect(page.getByTestId("sync")).toHaveText("live");
});

test("a draft follows other fields while typing", async ({ page, library }) => {
  await page.goto(await library.view("--edit"));
  await edit(page, "Mine");
  await title(page).press("End");
  library.apply(could);
  const priority = page.getByRole("combobox", { name: "priority" });
  await expect(priority).toHaveValue("could", { timeout: 4000 });
  // Neither the text, nor the focus, nor the caret moved.
  await page.keyboard.type(" and more");
  await expect(title(page)).toHaveValue("Mine and more");
  await page.getByRole("button", { name: "Preview changes" }).click();
  await expect(page.getByTestId("diff")).not.toContainText("priority: must");
  await writeButton(page).click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  expect(library.read(FILE)).toContain("priority: could");
  expect(library.read(FILE)).toContain('title: "Mine and more"');
});

test("two changes of one field need a decision", async ({ page, context, library }) => {
  const url = await library.view("--edit");
  await page.goto(url);
  const other = await context.newPage();
  await other.goto(url);
  for (const [tab, text] of [[page, "Mine"], [other, "Theirs"]] as const) await edit(tab, text);
  await other.getByRole("button", { name: "Preview changes" }).click();
  await writeButton(other).click();
  await expect(other.getByRole("dialog")).toHaveCount(0);

  const conflict = page.getByRole("alert", { name: "title also changed on disk" });
  await expect(conflict).toContainText("Theirs", { timeout: 4000 });
  await expect(title(page)).toHaveValue("Mine");
  const preview = page.getByRole("button", { name: "Preview changes" });
  await expect(preview).toBeDisabled();
  await conflict.getByRole("button", { name: "Keep mine" }).click();
  await preview.click();
  await expect(page.getByTestId("diff")).toContainText('-  title: "Theirs"');
  await writeButton(page).click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  expect(library.read(FILE)).toContain('title: "Mine"');

  await edit(page, "Mine again");
  library.apply(setTitle("Theirs again"));
  await conflict.getByRole("button", { name: "Use the one on disk" }).click({ timeout: 4000 });
  await expect(title(page)).toHaveValue("Theirs again");
  await expect(preview).toBeDisabled();
});

test("a change after the preview needs another preview", async ({ page, library }) => {
  await page.goto(await library.view("--edit"));
  await edit(page, "Mine");
  await page.getByRole("button", { name: "Preview changes" }).click();
  await expect(writeButton(page)).toBeVisible();
  // The page notices by itself...
  library.apply(could);
  await expect(page.getByRole("dialog")).toContainText("changed after this preview", { timeout: 4000 });
  await expect(writeButton(page)).toHaveCount(0);
  expect(library.read(FILE)).not.toContain("Mine");
  await retryButton(page).click();
  await expect(writeButton(page)).toBeVisible();
  // ...and the server does when the page could not.
  const listen = await deafen(page);
  library.apply(setTitle("Theirs"));
  await writeButton(page).click();
  await expect(page.getByRole("dialog")).toContainText("nothing was written");
  expect(library.read(FILE)).toContain('title: "Theirs"');
  await listen();
  await retryButton(page).click();
  // The same field: back to the form to decide.
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(page.getByRole("alert", { name: "title also changed on disk" })).toContainText("Theirs");
});

test("a write is not repeated when only loading it failed", async ({ page, library }) => {
  await page.goto(await library.view("--edit"));
  await edit(page, "Mine");
  await page.getByRole("button", { name: "Preview changes" }).click();
  await expect(writeButton(page)).toBeVisible();
  const writes: string[] = [];
  page.on("request", (request) => {
    if (request.method() === "POST") writes.push(new URL(request.url()).pathname);
  });
  await page.route("**/api/model", (route) => route.abort());
  await writeButton(page).click();
  await expect(page.getByRole("alert")).toContainText("Saved to disk.");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  expect(library.read(FILE)).toContain('title: "Mine"');
  await page.unroute("**/api/model");
  await page.getByRole("button", { name: "Retry loading" }).click();
  await expect(card(page, "FR-07").getByRole("heading", { level: 2 })).toHaveText("Mine");
  await expect(page.getByRole("alert")).toHaveCount(0);
  expect(writes).toEqual([expect.stringMatching(/^\/api\/changes\/[0-9a-f]+\/confirm$/)]);
});

test("a created node keeps the identity that was previewed", async ({ page, library }) => {
  await page.goto(await library.view("--edit"));
  await go(page, "#/n/FR-07");
  await page.getByRole("button", { name: "Add child" }).click();
  await page.getByLabel("ID", { exact: true }).fill("AC-LOAN-3");
  await page.getByRole("textbox", { name: "statement" }).fill("Given one, then two.");
  await page.getByRole("button", { name: "Preview creation" }).click();
  const nid = /\+\s+_nid: (n_\w+)/.exec(await page.getByTestId("diff").innerText())?.[1];
  expect(nid).toBeTruthy();
  await writeButton(page).click();
  await expect(card(page, "AC-LOAN-3")).toBeVisible();
  expect(library.read(FILE)).toContain(`_nid: ${nid}`);
});

test("a draft outlives the name and even the node it belongs to", async ({ page, library }) => {
  await page.goto(await library.view("--edit"));
  await edit(page, "Mine");
  library.apply([{ op: "rename", id: "FR-07", new_id: "FR-08" }]);
  await expect(card(page, "FR-08")).toBeVisible({ timeout: 4000 });
  await expect(page).toHaveURL(/#\/n\/FR-08$/);
  await expect(card(page, "FR-08").getByRole("textbox", { name: "title" })).toHaveValue("Mine");

  const text = library.read(FILE);
  library.apply([{ op: "delete", id: "FR-08" }]);
  const kept = page.getByRole("region", { name: "Draft of FR-08" });
  await expect(kept).toContainText("no longer in the model", { timeout: 4000 });
  await expect(title(page)).toHaveValue("Mine");
  await expect(kept.getByRole("button", { name: "Preview changes" })).toBeDisabled();
  // Restored, the draft goes back to its card and can be written.
  library.write(FILE, text);
  await expect(kept).toHaveCount(0, { timeout: 4000 });
  await card(page, "FR-08").getByRole("button", { name: "Preview changes" }).click();
  await writeButton(page).click();
  await expect(card(page, "FR-08").getByRole("heading", { level: 2 })).toHaveText("Mine");
  expect(library.read(FILE)).toContain('title: "Mine"');
});

test("creates, moves, flags and unflags", async ({ page, library }) => {
  await page.goto(await library.view("--edit"));
  const write = page.getByRole("button", { name: "Write to working tree" });
  await go(page, "#/n/FR-07");
  await page.getByRole("button", { name: "Add child" }).click();
  await page.getByLabel("ID", { exact: true }).fill("AC-LOAN-3");
  await page.getByRole("textbox", { name: "statement" }).fill("Given one, then two.");
  await page.getByRole("button", { name: "Preview creation" }).click();
  await write.click();
  await expect(card(page, "AC-LOAN-3")).toBeVisible();

  const child = card(page, "AC-LOAN-3");
  await child.getByRole("button", { name: "Move", exact: true }).click();
  await page.getByLabel("Position").selectOption("start");
  await page.getByRole("button", { name: "Preview move" }).click();
  await write.click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  const text = library.read(FILE);
  expect(text.indexOf("AC-LOAN-3")).toBeLessThan(text.indexOf("AC-LOAN-1"));

  await child.getByRole("button", { name: "Mark suspicious" }).click();
  await write.click();
  await expect(child.getByRole("button", { name: "Clear suspicious" })).toBeVisible();
  expect(library.read(FILE)).toContain("_flag: suspicious");
  await go(page, "#/view/table?attention=flagged");
  await expect(page.locator("tbody tr").filter({ hasText: "AC-LOAN-3" })).toContainText("flagged");
  await go(page, "#/n/AC-LOAN-3");
  await child.getByRole("button", { name: "Clear suspicious" }).click();
  await write.click();
  await expect(child.getByRole("button", { name: "Mark suspicious" })).toBeVisible();
  expect(library.read(FILE)).not.toContain("_flag");
});

test("the offline HTML works from file:// without network", async ({ page, demo }) => {
  const file = join(demo.root, "model.html");
  demo.run("export", "--html", file);
  const requests: string[] = [];
  page.on("request", (request) => requests.push(request.url()));
  await page.goto(pathToFileURL(file).href);
  await expect(page.getByTestId("provenance")).toContainText("static file");
  await go(page, "#/n/FR-07");
  await expect(symbol(page, "FR-07")).toBeVisible();
  await expect(page.getByRole("button", { name: "Reload" })).toHaveCount(0);
  expect(requests.filter((url) => /^(http|ws)/.test(url))).toEqual([]);
});

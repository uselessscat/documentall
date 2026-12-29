import { expect, go, test } from "./support/dall";
import { at, card, drag, layer, lines, node, point, press, still, symbol, visits } from "./support/page";

test("traces a path between distant nodes with the same boxes and graph", async ({ page, library }) => {
  await page.goto(await library.view());
  await go(page, "#/view/trace?from=OBL-07&depth=3");
  await page.locator('.box[data-key$="/n:FR-07"] .face').click();
  await expect(page.getByTestId("chain")).toContainText("ADR-CARD-2");
  await expect(card(page, "FR-07")).toBeVisible();
  // Without the node in between there is no path.
  await press(page, "ADR-CARD-2", "right");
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
  await expect.poll(async () => (await node(page, "FR-07")).strength).toBe(0.76);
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
  // Traceability's filter keeps only the matches, not their neighbors.
  await expect(at(page, "n:FR-07")).toHaveCount(0);
  await page.getByRole("spinbutton").fill("3");
  await page.getByRole("spinbutton").press("Enter");
  await expect(at(page, "n:AC-LOAN-1")).toContainText("3 steps away");
});

test("pointing at a node outside the path shows it, and only it", async ({ page, library }) => {
  await page.goto(await library.view());
  await go(page, "#/view/trace?from=OBL-07&depth=2&to=ADR-CARD-2");
  await expect.poll(async () => (await node(page, "ADR-CARD-1")).strength).toBe(0.15);
  const before = await node(page, "ADR-CARD-1");
  await point(page, "ADR-CARD-1");
  /** Color that its outline has now. */
  const outline = (id: string) =>
    page.locator(".graph-stage").evaluate((stage, id) => {
      const { sigma } = stage as unknown as { sigma: { getNodeDisplayData: (id: string) => { outline: string } } };
      return sigma.getNodeDisplayData(id).outline;
    }, id);
  expect(await outline("ADR-CARD-1")).not.toBe(before.color);
  const other = await node(page, "FR-07");
  expect(other.strength).toBe(0.15);
  expect(await outline("FR-07")).toBe(other.color);
  expect((await lines(page)).filter(({ opacity }) => opacity > 0.15)).toHaveLength(1);
  await point(page, "OBL-07");
  expect(await outline("ADR-CARD-1")).toBe(before.color);
});

test("the history of a trace does not fade, and leads back to what it opened", async ({ page, library }) => {
  await page.goto(await library.view());
  await go(page, "#/view/trace?from=OBL-07&depth=2");
  const box = (id: string) => page.locator(`.box[data-key$="n:${id}"]`);
  await expect(box("FR-07")).toBeVisible();
  await expect(visits(page)).toHaveText(["OBL-07"]);
  await box("ADR-CARD-2").locator(".face").click();
  await box("FR-07").locator(".face").click();
  await expect(visits(page)).toHaveText(["FR-07", "ADR-CARD-2", "OBL-07"]);
  await page.mouse.move(5, 5);
  for (const visit of await visits(page).all()) await expect(visit).toHaveCSS("opacity", "1");
  await visits(page).nth(1).getByRole("link").click();
  await expect(page).toHaveURL(/view\/trace\?.*from=OBL-07.*to=ADR-CARD-2/);
  await expect(visits(page)).toHaveText(["ADR-CARD-2", "FR-07", "OBL-07"]);
});

test("selects a trace start by keyboard and previews references", async ({ page, library }) => {
  await page.goto(await library.view());
  await go(page, "#/view/trace?from=OBL-07");
  const start = page.getByRole("combobox", { name: "Start node" });
  await start.fill("library card");
  await expect(page.getByRole("listbox").getByRole("option").first()).toContainText("FR-07");
  await start.press("Enter");
  await expect(start).toHaveValue("FR-07");
  // Its type is read inside the same box.
  const box = page.locator("div").filter({ has: start }).last();
  await expect(box).toContainText("Functional requirement");
  await expect(box).toHaveCSS("border-top-width", "1px");
  await expect(start).toHaveCSS("border-top-width", "0px");
  await expect(page).toHaveURL(/from=FR-07/);
  await at(page, "n:FR-07").locator(".face").click();
  const link = card(page, "FR-07").getByTestId("outgoing").getByRole("link", { name: "BOOK-LOAN" });
  await link.hover();
  await expect(page.getByRole("tooltip")).toContainText("BOOK-LOAN");
  await page.keyboard.press("Escape");
  await expect(page.getByRole("tooltip")).toHaveCount(0);
});

test("another depth rearranges the graph, both when it grows and when it shrinks", async ({ page, library }) => {
  await page.goto(await library.view());
  await go(page, "#/view/trace?from=OBL-07&depth=2");
  await still(page);
  for (const [depth, count] of [
    [1, 3],
    [2, 5],
  ] as const) {
    // What was put far away by hand comes back with the rest.
    await drag(page, "LEGAL-LOAN", 60, 160);
    await page.mouse.up();
    await still(page);
    const far = (await node(page, "LEGAL-LOAN")).place;
    await page.getByRole("spinbutton", { name: "Depth" }).fill(String(depth));
    await page.keyboard.press("Tab");
    await expect(page.locator(".graph")).toHaveAttribute("data-nodes", String(count));
    await still(page);
    const [near, start] = [(await node(page, "LEGAL-LOAN")).place, (await node(page, "OBL-07")).place];
    expect(Math.hypot(near.x - far.x, near.y - far.y)).toBeGreaterThan(30);
    expect(Math.hypot(near.x - start.x, near.y - start.y)).toBeLessThan(110);
  }
});

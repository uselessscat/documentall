import type { Page } from "@playwright/test";
import { expect, go, test } from "./support/dall";
import { card } from "./support/page";

test("a row opens its card at the side of the table", async ({ page, library }) => {
  await page.goto(await library.view());
  await go(page, "#/view/table?sort=id");
  const table = page.getByRole("region", { name: "Nodes" });
  const row = (id: string) =>
    table.getByRole("row").filter({ has: page.getByRole("rowheader", { name: id, exact: true }) });
  // Fields that a profile declares are not columns.
  await expect(table.getByRole("columnheader").filter({ hasText: /title|status$|priority|owner/ })).toHaveCount(0);
  await expect(page.getByTestId("node-card")).toHaveCount(0);

  await row("FR-07").getByRole("cell").last().click();
  await expect(card(page, "FR-07")).toContainText("Require a library card");
  await expect(row("FR-07")).toHaveAttribute("aria-current", "true");
  expect(page.url()).toContain("#/view/table?sort=id&open=FR-07");

  // Links of the card stay in the table, and so does the back button.
  await card(page, "FR-07").getByRole("link", { name: "BOOK-LOAN", exact: true }).click();
  await expect(card(page, "BOOK-LOAN")).toBeVisible();
  await expect(card(page, "FR-07")).toHaveCount(0);
  await page.goBack();
  await expect(card(page, "FR-07")).toBeVisible();

  // Its prose is read over the panel, and the table stays at hand.
  await card(page, "FR-07").getByRole("button", { name: "Expand statement" }).click();
  const reader = page.getByRole("dialog", { name: "FR-07: statement" });
  await expect(reader).toBeVisible();
  const [panel, covered] = await Promise.all([
    page.getByRole("region", { name: "Card" }).boundingBox(),
    reader.boundingBox(),
  ]);
  expect(covered).toEqual(panel);
  await row("OBL-07").getByRole("cell").last().click();
  await expect(reader).toHaveCount(0);
  await expect(card(page, "OBL-07")).toBeVisible();
  await page.goBack();
  await card(page, "FR-07").getByRole("button", { name: "Expand statement" }).click();
  await expect(reader).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(reader).toHaveCount(0);

  await card(page, "FR-07").getByRole("button", { name: "Close FR-07" }).click();
  await expect(page.getByTestId("node-card")).toHaveCount(0);
  await row("OBL-07").getByRole("link", { name: "OBL-07", exact: true }).click();
  await card(page, "OBL-07").getByRole("link", { name: "Open in Explore" }).click();
  await expect(page.locator(".boxes").locator('[data-id="OBL-07"][data-testid=node-card]')).toBeVisible();
});

/** IDs of the rows, in order, with what is said before each one. */
const listed = (page: Page) => page.getByRole("region", { name: "Nodes" }).getByRole("rowheader");
const pin = (page: Page, id: string) => page.getByRole("button", { name: `Pin ${id}`, exact: true }).first();
const handle = (page: Page, id: string) => page.getByRole("button", { name: `Move ${id} with the arrow keys` });

test("pinned rows stay at the top, in the order given by hand, until starting over", async ({ page, library }) => {
  await page.goto(await library.view());
  await go(page, "#/view/table?sort=id");
  const pinned = page.getByRole("rowgroup", { name: "Pinned" }).getByRole("rowheader");
  await expect(listed(page).first()).toBeVisible();
  const all = await listed(page).count();
  for (const id of ["OBL-07", "FR-07", "BOOK-LOAN"]) await pin(page, id).click();
  await expect(pinned).toHaveText(["OBL-07", "FR-07", "BOOK-LOAN"]);
  await expect(listed(page)).toHaveCount(all);

  // Dropping it does not open its card.
  const [from, to] = await Promise.all([handle(page, "BOOK-LOAN").boundingBox(), handle(page, "OBL-07").boundingBox()]);
  if (!from || !to) throw new Error("out of sight");
  await page.mouse.move(from.x + from.width / 2, from.y + from.height / 2);
  await page.mouse.down();
  await page.mouse.move(to.x + 200, to.y + 4, { steps: 12 });
  await expect(pinned).toHaveText(["BOOK-LOAN", "OBL-07", "FR-07"]);
  await page.mouse.up();
  await page.mouse.move(5, 5);
  await expect(page.getByTestId("node-card")).toHaveCount(0);
  await handle(page, "BOOK-LOAN").press("ArrowDown");
  await expect(handle(page, "BOOK-LOAN")).toBeFocused();
  await handle(page, "BOOK-LOAN").press("ArrowDown");
  await expect(pinned).toHaveText(["OBL-07", "FR-07", "BOOK-LOAN"]);

  // A release outside the window may leave no pointerup in the page.
  const source = handle(page, "BOOK-LOAN");
  const pointer = { pointerId: 42, pointerType: "mouse", button: 0 };
  const startDrag = () => source.dispatchEvent("pointerdown", { ...pointer, buttons: 1 });
  const move = (buttons: number) =>
    page.evaluate((event) => window.dispatchEvent(new PointerEvent("pointermove", event)), {
      ...pointer,
      clientY: to.y,
      buttons,
    });
  await startDrag();
  await expect(source).toHaveClass(/cursor-grabbing/);
  await move(0);
  await expect(source).not.toHaveClass(/cursor-grabbing/);
  await expect(pinned).toHaveText(["OBL-07", "FR-07", "BOOK-LOAN"]);
  await startDrag();
  await expect(source).toHaveClass(/cursor-grabbing/);
  await page.keyboard.press("Escape");
  await move(1);
  await expect(source).not.toHaveClass(/cursor-grabbing/);
  await expect(pinned).toHaveText(["OBL-07", "FR-07", "BOOK-LOAN"]);

  // Neither the filters, another view nor the scroll take them away.
  await page.getByRole("searchbox", { name: "Filter" }).fill("AC-LOAN");
  await expect(listed(page)).toHaveText(["OBL-07", "FR-07", "BOOK-LOAN", "AC-LOAN-1", "AC-LOAN-2"]);
  await page.getByRole("searchbox", { name: "Filter" }).fill("");
  const views = page.getByRole("navigation", { name: "Views" });
  await views.getByRole("link", { name: "Matrix" }).click();
  await views.getByRole("link", { name: "Table" }).click();
  await page.setViewportSize({ width: 1400, height: 560 });
  const top = () => pinned.first().boundingBox();
  const before = await top();
  await page.locator(".table-scroll").evaluate((area) => area.scrollTo(0, area.scrollHeight));
  await expect(listed(page).last()).toBeInViewport();
  expect(await top()).toEqual(before);

  await pin(page, "FR-07").click();
  await expect(pinned).toHaveText(["OBL-07", "BOOK-LOAN"]);
  await page.getByRole("button", { name: "Start over" }).click();
  await expect(pinned).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Start over" })).toHaveCount(0);
});

test("a row shows what it is linked to as rows below it", async ({ page, library }) => {
  await page.goto(await library.view());
  await go(page, "#/view/table?q=FR-07");
  await expect(listed(page)).toHaveText(["FR-07"]);
  const links = (id: string) => page.getByRole("button", { name: `Links of ${id}`, exact: true });
  await links("FR-07").click();
  const below = ["derives from → BOOK-LOAN", "constrained by → ADR-CARD-2", "contains AC-LOAN-1", "contains AC-LOAN-2"];
  await expect(listed(page)).toHaveText(["FR-07", ...below]);
  // They are rows like the others: they open their card, are pinned and unfold.
  await links("ADR-CARD-2").click();
  await expect(listed(page).nth(3)).toHaveText("satisfies → OBL-07");
  // Each level starts further to the right, with its arrow; the pins stay in their column.
  const left = async (name: string) =>
    (await page.getByRole("button", { name, exact: true }).first().boundingBox())?.x ?? 0;
  const [first, second, third] = [
    await left("Links of FR-07"),
    await left("Links of ADR-CARD-2"),
    await left("Links of OBL-07"),
  ];
  expect(second - first).toBeGreaterThan(20);
  expect(third - second).toBeCloseTo(second - first, 0);
  expect(await left("Pin OBL-07")).toBe(await left("Pin FR-07"));
  const reset = page.getByRole("button", { name: "Start over" });
  await expect(reset).toBeVisible();
  await links("FR-07").click();
  await expect(listed(page)).toHaveText(["FR-07"]);
  await expect(reset).toHaveCount(0);
  await links("FR-07").click();
  await expect(listed(page).nth(3)).toHaveText("satisfies → OBL-07");

  await page
    .getByRole("row")
    .filter({ has: page.getByRole("rowheader", { name: "satisfies → OBL-07" }) })
    .getByRole("cell")
    .last()
    .click();
  await expect(card(page, "OBL-07")).toBeVisible();
  await links("FR-07").click();
  await expect(listed(page)).toHaveText(["FR-07"]);
  await links("FR-07").click();
  await pin(page, "ADR-CARD-2").click();
  await expect(page.getByRole("rowgroup", { name: "Pinned" }).getByRole("rowheader")).toHaveText(["ADR-CARD-2"]);
});

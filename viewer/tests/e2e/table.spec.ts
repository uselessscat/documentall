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
  const [panel, covered] = await Promise.all([page.getByRole("region", { name: "Card" }).boundingBox(), reader.boundingBox()]);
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

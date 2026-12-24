import { expect, go, test } from "./support/dall";
import { card } from "./support/page";

test("opens the configured start document and offers the way back to it", async ({ page, library }) => {
  library.write("documentall.toml", 'name = "documentall-library"\nstart = "FR-07"\n');
  await page.goto(await library.view());
  await expect(card(page, "FR-07")).toBeVisible();
  await expect(page).toHaveURL(/#\/n\/FR-07$/);

  // The selected view is respected after landing.
  await page.getByRole("navigation", { name: "Views" }).getByRole("link", { name: "Table" }).click();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Table");
  await expect(page).toHaveURL(/#\/view\/table$/);
  await go(page, "#/n/ADR-CARD-2");
  await expect(card(page, "ADR-CARD-2")).toBeVisible();

  // From anywhere, Start here returns to the configured document.
  await page.getByRole("link", { name: "Start here" }).click();
  await expect(card(page, "FR-07")).toBeVisible();
  await expect(page).toHaveURL(/#\/n\/FR-07$/);

  // Start over also returns to it instead of an empty Explore.
  await page.getByRole("button", { name: "Start over" }).click();
  await expect(card(page, "FR-07")).toBeVisible();
  await expect(page).toHaveURL(/#\/n\/FR-07$/);
});

test("an explicit deep link wins over the start document", async ({ page, library }) => {
  library.write("documentall.toml", 'name = "documentall-library"\nstart = "FR-07"\n');
  const url = await library.view();
  await page.goto(`${url}#/n/ADR-CARD-2`);
  await expect(card(page, "ADR-CARD-2")).toBeVisible();
  await expect(card(page, "FR-07")).toHaveCount(0);
  await expect(page).toHaveURL(/#\/n\/ADR-CARD-2$/);
});

test("an explicit view address wins over the start document", async ({ page, library }) => {
  library.write("documentall.toml", 'name = "documentall-library"\nstart = "FR-07"\n');
  await page.goto(`${await library.view()}#/view/table`);
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Table");
  await expect(card(page, "FR-07")).toHaveCount(0);
  await expect(page).toHaveURL(/#\/view\/table$/);
});

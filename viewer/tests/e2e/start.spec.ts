import { expect, go, test } from "./support/dall";
import { card, drag, FR, inSight, lines, node, still } from "./support/page";

test("opens the configured start document and offers the way back to it", async ({ page, library }) => {
  library.write("documentall.toml", 'name = "documentall-library"\nstart = "FR-07"\n');
  await page.goto(await library.view());
  await expect(card(page, "FR-07")).toBeVisible();
  await expect(page).toHaveURL(/#\/n\/FR-07$/);
  const component = "t:_std::docs::fr";
  const composition = JSON.stringify([FR, "composes", component]);
  await expect.poll(async () => (await lines(page)).map(({ key }) => key)).toContain(composition);
  await still(page);
  for (const id of [FR, component]) expect(await inSight(page, id), id).toBe(true);

  // Start over releases a dragged node even when it returns to the same document.
  const position = async () => (await node(page, "FR-07")).place;
  const before = await position();
  const graph = await page.getByRole("region", { name: "Graph", exact: true }).boundingBox();
  if (!graph) throw new Error("The graph must be visible");
  await drag(page, "FR-07", (await node(page, "FR-07")).x < graph.x + graph.width / 2 ? 110 : -110, 0);
  await page.mouse.up();
  const dropped = await position();
  expect(Math.abs(dropped.x - before.x)).toBeGreaterThan(50);
  await page.getByRole("button", { name: "Start over" }).click();
  await expect(card(page, "FR-07")).toBeVisible();
  await expect.poll(async () => Math.abs((await position()).x - dropped.x)).toBeGreaterThan(30);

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

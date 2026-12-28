import { expect, go, test } from "./support/dall";
import { card, FR, symbol } from "./support/page";

test("opens the configured start document and offers the way back to it", async ({ page, library }) => {
  library.write("documentall.toml", 'name = "documentall-library"\nstart = "FR-07"\n');
  await page.goto(await library.view());
  await expect(card(page, "FR-07")).toBeVisible();
  await expect(page).toHaveURL(/#\/n\/FR-07$/);
  const component = "t:_std::docs::fr";
  const composition = JSON.stringify([FR, "composes", component]);
  await expect(page.locator(`.graph .svelte-flow__edge[data-id=${JSON.stringify(composition)}]`)).toBeVisible();
  await expect(symbol(page, FR)).toBeInViewport();
  await expect(symbol(page, component)).toBeInViewport();

  // Start over releases a dragged node even when it returns to the same document.
  const startNode = symbol(page, "FR-07");
  const position = () => startNode.evaluate((node) => {
    const { x, y } = new DOMMatrix(getComputedStyle(node).transform).transformPoint();
    return { x, y };
  });
  const before = await position();
  const [node, graph] = await Promise.all([startNode.boundingBox(), page.getByRole("region", { name: "Graph", exact: true }).boundingBox()]);
  if (!node || !graph) throw new Error("The start node and graph must be visible");
  const x = node.x + node.width / 2;
  const y = node.y + node.height / 2;
  const dx = x < graph.x + graph.width / 2 ? 110 : -110;
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + dx, y, { steps: 12 });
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

import { expect, go, test } from "./support/dall";
import { card } from "./support/page";

test("the matrix shows which nodes of a type lack a link", async ({ page, library }) => {
  await page.goto(await library.view());
  await go(page, "#/view/matrix");
  await page.getByRole("button", { name: "Architecture decision to Obligation: 1 of 2" }).click();
  const detail = page.getByTestId("links");
  await expect(detail).toContainText("1 Architecture decision without this link");
  await expect(card(page, "ADR-CARD-1")).toHaveCount(0);

  // Its card is read below the links, which stay at hand.
  await detail.getByRole("link", { name: "ADR-CARD-1" }).click();
  await expect(card(page, "ADR-CARD-1")).toBeVisible();
  await expect(page).toHaveURL(/view\/matrix\?.*open=ADR-CARD-1/);
  await expect(detail.getByRole("link", { name: "ADR-CARD-1" })).toHaveAttribute("aria-current", "true");
  const [above, below] = await Promise.all([
    detail.boundingBox(),
    page.getByRole("region", { name: "Card" }).boundingBox(),
  ]);
  if (!above || !below) throw new Error("out of sight");
  expect(below.x).toBe(above.x);
  expect(below.y).toBeGreaterThan(above.y + above.height);
  await detail.getByRole("link", { name: "OBL-07" }).click();
  await expect(card(page, "OBL-07")).toBeVisible();
  await expect(page.getByTestId("node-card")).toHaveCount(1);

  // Without the card, or in another cell, the links have all the room.
  await card(page, "OBL-07").getByRole("button", { name: "Close OBL-07" }).click();
  await expect(page.getByTestId("node-card")).toHaveCount(0);
  await expect(detail).toBeVisible();
  await detail.getByRole("link", { name: "OBL-07" }).click();
  await page.locator(".matrix").getByRole("button", { pressed: false }).first().click();
  await expect(detail).toBeVisible();
  await expect(page.getByTestId("node-card")).toHaveCount(0);
});

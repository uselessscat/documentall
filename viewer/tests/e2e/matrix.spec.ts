import { expect, go, test } from "./support/dall";
import { card } from "./support/page";

test("the matrix shows which nodes of a type lack a link", async ({ page, library }) => {
  await page.goto(await library.view());
  await go(page, "#/view/matrix");
  await page.getByRole("button", { name: "Architecture decision to Obligation: 1 of 2" }).click();
  const detail = page.getByTestId("links");
  await expect(detail).toContainText("1 Architecture decision without this link");
  await detail.getByRole("link", { name: "ADR-CARD-1" }).click();
  await expect(card(page, "ADR-CARD-1")).toBeVisible();
});

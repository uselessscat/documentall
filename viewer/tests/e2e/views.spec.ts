import { expect, test } from "./support/dall";

for (const example of ["library", "demo"] as const) {
  test(`every view of ${example} renders`, async ({ page, library, demo }) => {
    await page.goto(await (example === "library" ? library : demo).view());
    for (const name of ["Explore", "Table", "Traceability", "Matrix", "Coverage"]) {
      await page.getByRole("navigation", { name: "Views" }).getByRole("link", { name }).click();
      await expect(page.getByRole("heading", { level: 1 })).toHaveText(name);
    }
  });
}

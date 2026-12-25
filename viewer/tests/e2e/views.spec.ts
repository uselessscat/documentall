import { expect, go, test } from "./support/dall";
import { card } from "./support/page";

for (const example of ["library", "demo"] as const) {
  test(`every view of ${example} renders`, async ({ page, library, demo }) => {
    await page.goto(await (example === "library" ? library : demo).view());
    for (const name of ["Explore", "Traceability", "Table", "Matrix", "Checks"]) {
      await page.getByRole("navigation", { name: "Views" }).getByRole("link", { name }).click();
      await expect(page.getByRole("heading", { level: 1 })).toHaveText(name);
    }
  });
}

test("Checks shows what a type asks and leads to the documents that do not meet it", async ({ page, library }) => {
  library.write(
    "types/pledge.dall",
    '_type pledge {\n  _field owner {\n    kind: string\n  }\n\n  _check owned {\n    strategy: field\n    field: owner\n    severity: warning\n    message: "Somebody answers for it"\n  }\n}\n',
  );
  library.apply([{ op: "create", type: "pledge", id: "PLEDGE-1", file: "PLEDGE-1.dall", fields: {} }]);
  await page.goto(await library.view());
  await go(page, "#/view/checks");
  // What passes is only a mark; what fails says why and where.
  const types = page.getByRole("list", { name: "Checks by type" }).getByRole("listitem");
  await expect(types.first()).toContainText("owned: fails");
  await expect(types.filter({ hasText: "Functional requirement" }).first()).toContainText("approved has ac: passes");
  await expect(page.getByRole("navigation", { name: "Views" }).getByRole("link", { name: "Checks" })).toContainText("1");
  const failure = page.getByRole("group", { name: "owned" });
  await expect(failure).toContainText("Somebody answers for it");
  await failure.getByRole("link", { name: "PLEDGE-1" }).click();
  await expect(card(page, "PLEDGE-1")).toBeVisible();
});

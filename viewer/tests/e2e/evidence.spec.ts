import { expect, go, test } from "./support/dall";
import { card } from "./support/page";

test("a card shows what its tests point to and their state", async ({ page, library }) => {
  library.write("documentall.toml", 'name = "library"\n\n[tests.run]\nkind = "junit"\npaths = ["run.xml"]\n');
  library.write(
    "types/checked.dall",
    "_type checked {\n  _check run {\n    strategy: run\n    optional: true\n  }\n}\n",
  );
  library.write("run.xml", '<testsuite name="loans"><testcase name="lends"><failure/></testcase></testsuite>');
  const text = (value: string) => ({ kind: "string" as const, value });
  library.apply([
    {
      op: "create",
      type: "checked",
      id: "CHECK-1",
      file: "checks/CHECK-1.dall",
      fields: { _test: text("loans::lends") },
    },
  ]);
  await page.goto(await library.view());
  await go(page, "#/n/CHECK-1");
  const checks = card(page, "CHECK-1").getByRole("group", { name: "Checks" });
  // Folded, it already says what fails.
  await expect(checks.locator("summary")).toContainText("run: evidence fails");
  await expect(checks.getByText("loans::lends")).toBeHidden();
  await checks.locator("summary").click();
  await expect(checks.getByText("run: failed", { exact: true })).toBeVisible();

  await go(page, "#/view/table?sort=id");
  const table = page.getByRole("region", { name: "Nodes" });
  await expect(table.getByRole("columnheader", { name: "test", exact: true })).toBeVisible();
  const row = table.getByRole("row").filter({ has: page.getByRole("rowheader", { name: "CHECK-1", exact: true }) });
  await expect(row).toContainText("loans::lends (run: failed)");
});

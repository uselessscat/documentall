import { expect, go, test } from "./support/dall";
import { card } from "./support/page";

test("a card shows what its tests point to and their state", async ({ page, library }) => {
  library.write("documentall.toml", 'name = "library"\n\n[tests.run]\nkind = "junit"\npaths = ["run.xml"]\n');
  library.write("types/checked.dall", "_type checked {\n  _test: run\n}\n");
  library.write("run.xml", '<testsuite name="loans"><testcase name="lends"><failure/></testcase></testsuite>');
  const text = (value: string) => ({ kind: "string" as const, text: value });
  library.apply([
    { op: "create", type: "checked", id: "CHECK-1", file: "checks/CHECK-1.dall", fields: { _test: text("loans::lends") } },
  ]);
  await page.goto(await library.view());
  await go(page, "#/n/CHECK-1");
  await expect(card(page, "CHECK-1").getByText("run: failed", { exact: true })).toBeVisible();
});

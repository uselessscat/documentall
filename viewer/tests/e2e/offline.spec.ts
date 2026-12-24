import { existsSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { expect, go, test } from "./support/dall";
import { symbol } from "./support/page";

test("the exported folder works from file:// without network", async ({ page, demo }) => {
  const dir = join(demo.root, "model");
  demo.run("export", "--html", dir);
  for (const file of ["index.html", "app.js", "app.css", "data.js", "assets/external/rfc9110.txt"]) {
    expect(existsSync(join(dir, file)), file).toBe(true);
  }
  const requests: string[] = [];
  page.on("request", (request) => requests.push(request.url()));
  await page.goto(pathToFileURL(join(dir, "index.html")).href);
  await expect(page.getByTestId("provenance")).toContainText("static file");
  await go(page, "#/n/FR-07");
  await expect(symbol(page, "FR-07")).toBeVisible();
  await expect(page.getByRole("button", { name: "Reload" })).toHaveCount(0);
  expect(requests.filter((url) => /^(http|ws)/.test(url))).toEqual([]);
});

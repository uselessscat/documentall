import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { expect, go, test } from "./support/dall";
import { symbol } from "./support/page";

test("relative Markdown links and images point to copied assets", async ({ page, library }) => {
  mkdirSync(join(library.root, "requirements/_assets"), { recursive: true });
  library.write(
    "requirements/_assets/card.svg",
    '<svg xmlns="http://www.w3.org/2000/svg"><rect width="1" height="1"/></svg>',
  );
  library.write("requirements/_assets/card.txt", "download");
  library.apply([
    {
      op: "set",
      id: "FR-07",
      field: "statement",
      value: {
        kind: "prose",
        value: "![Card diagram](_assets/card.svg)\n\n[Download card](_assets/card.txt)\n",
      },
    },
  ]);
  const dir = join(library.root, "site");
  library.run("export", "--html", dir);
  expect(existsSync(join(dir, "assets/requirements/_assets/card.svg"))).toBe(true);
  expect(existsSync(join(dir, "assets/requirements/_assets/card.txt"))).toBe(true);
  await page.goto(pathToFileURL(join(dir, "index.html")).href);
  await go(page, "#/n/FR-07");
  const card = page.locator('[data-testid=node-card][data-id="FR-07"]');
  await expect(card.getByRole("img", { name: "Card diagram" })).toHaveAttribute(
    "src",
    "assets/requirements/_assets/card.svg",
  );
  await expect(card.getByRole("link", { name: "Download card" })).toHaveAttribute(
    "href",
    "assets/requirements/_assets/card.txt",
  );
});

test("the exported folder works from file:// without network", async ({ page, demo }) => {
  const dir = join(demo.root, "site");
  demo.run("export", "--html", dir);
  for (const file of ["index.html", "app.js", "app.css", "data.js", "export.jsonl", "assets/external/rfc9110.txt"]) {
    expect(existsSync(join(dir, file)), file).toBe(true);
  }
  // A published site can have text there for who does not run JavaScript.
  const index = join(dir, "index.html");
  const empty = '<div id="app"></div>';
  const html = readFileSync(index, "utf8");
  expect(html).toContain(empty);
  writeFileSync(index, html.replace(empty, '<div id="app"><p>Text without JavaScript</p></div>'));
  const requests: string[] = [];
  page.on("request", (request) => requests.push(request.url()));
  await page.goto(pathToFileURL(join(dir, "index.html")).href);
  await expect(page.getByTestId("provenance")).toContainText("static file");
  await expect(page.getByText("Text without JavaScript")).toHaveCount(0);
  await go(page, "#/n/FR-07");
  await expect(symbol(page, "FR-07")).toBeVisible();
  await expect(page.getByRole("button", { name: "Reload" })).toHaveCount(0);
  expect(requests.filter((url) => /^(http|ws)/.test(url))).toEqual([]);
});

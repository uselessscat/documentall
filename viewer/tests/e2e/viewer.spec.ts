import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { expect, go, test } from "./dall";

const FILE = "requirements/FR-14.dall";
const card = "[data-testid=node-card]";

test("reads, searches and follows references without writing", async ({ page, bank }) => {
  const methods = new Set<string>();
  page.on("request", (request) => methods.add(request.method()));
  await page.goto(await bank.view("--as-of", "2026-12-24"));
  await expect(page.getByTestId("provenance")).toContainText("2026-12-24");
  await expect(page.getByTestId("provenance")).toContainText("read-only");
  await expect(page.locator(".cards > li")).toHaveCount(18);

  await page.keyboard.press("Control+k");
  await page.getByRole("combobox", { name: "Go to" }).fill("informed");
  await page.keyboard.press("Enter");
  await expect(page.locator(card)).toHaveAttribute("data-id", "FR-14");
  await expect(page.getByRole("button", { name: "Edit fields" })).toHaveCount(0);

  await page.getByTestId("outgoing").getByRole("link", { name: "BP.AD.PR-3" }).click();
  await expect(page.locator(card)).toHaveAttribute("data-id", "BP.AD.PR-3");
  await expect(page.getByTestId("incoming")).toContainText("FR-14");
  await page.goBack();
  await expect(page.locator(card)).toHaveAttribute("data-id", "FR-14");

  await page.getByTestId("outgoing").getByRole("link", { name: "ADR.PRIV-2" }).click({ modifiers: ["Shift"] });
  await expect(page.getByTestId("side-card")).toHaveAttribute("data-id", "ADR.PRIV-2");
  expect([...methods]).toEqual(["GET"]);
});

test("draws the graph and explains a clicked relation", async ({ page, bank }) => {
  await page.goto(await bank.view());
  await go(page, "#/view/graph");
  const graph = page.locator(".graph");
  await expect(graph).toHaveAttribute("data-state", "ready");
  await expect(graph).toHaveAttribute("data-nodes", "18");

  await go(page, "#/view/graph?edge=derives_from&min=1");
  await expect(graph).toHaveAttribute("data-nodes", "2");
  await expect(graph).toHaveAttribute("data-edges", "1");
  await expect(graph).toHaveAttribute("data-state", "ready");
  // Hover a cross around the center, where the only edge passes, until the
  // cursor announces it. Repeated clicks would zoom instead.
  const box = await graph.boundingBox();
  if (!box) throw new Error("the graph has no size");
  const offsets = Array.from({ length: 61 }, (_, index) => (index % 2 ? 1 : -1) * Math.ceil(index / 2) * 4);
  let found = false;
  for (const [dx, dy] of offsets.flatMap((offset) => [[offset, 0], [0, offset]] as const)) {
    const [x, y] = [box.x + box.width / 2 + dx, box.y + box.height / 2 + dy];
    await page.mouse.move(x, y);
    await page.waitForTimeout(20);
    found = await page.evaluate(([px = 0, py = 0]) => {
      const element = document.elementFromPoint(px, py);
      return element !== null && getComputedStyle(element).cursor === "pointer";
    }, [x, y]);
    if (found) {
      await page.mouse.click(x, y);
      break;
    }
  }
  expect(found).toBe(true);
  await expect(page.getByTestId("edge-detail")).toContainText("derives");
});

test("traces a path between distant nodes", async ({ page, bank }) => {
  await page.goto(await bank.view());
  await go(page, "#/view/trace?from=OBL-12");
  await page.locator(".levels").getByRole("button", { name: /FR-14/ }).first().click();
  await expect(page.getByTestId("chain")).toContainText("ADR.PRIV-2");
});

for (const example of ["bank", "demo"] as const) {
  test(`every view of ${example} renders`, async ({ page, bank, demo }) => {
    await page.goto(await (example === "bank" ? bank : demo).view());
    for (const name of [
      "Cards", "List", "Table", "Graph", "Processes", "Traceability", "Matrix", "Coverage", "Sources", "Needs attention",
    ]) {
      await page.getByRole("navigation", { name: "Views" }).getByRole("link", { name }).click();
      await expect(page.getByRole("heading", { level: 1 })).toHaveText(name);
    }
  });
}

test("edits with a preview and writes only on confirmation", async ({ page, bank }) => {
  const before = bank.read(FILE);
  await page.goto(await bank.view("--edit"));
  expect(page.url()).not.toContain("token");
  await go(page, "#/n/FR-14");
  await page.getByRole("button", { name: "Edit fields" }).click();
  await page.getByRole("textbox", { name: "title" }).fill("Record valid consent");
  await page.getByRole("button", { name: "Preview changes" }).click();
  await expect(page.getByTestId("diff")).toContainText('+  title: "Record valid consent"');
  expect(bank.read(FILE)).toBe(before);

  await page.getByRole("button", { name: "Write to working tree" }).click();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Record valid consent");
  expect(bank.read(FILE)).toContain('title: "Record valid consent"');

  // Writing never acknowledges; that is a separate, explicit action.
  await expect(page.locator(card)).toContainText("ack stale");
  await page.getByRole("button", { name: "Acknowledge as read" }).click();
  await page.getByRole("button", { name: "Write to working tree" }).click();
  await expect(page.locator(card)).toContainText("ack ok");
  bank.run("check", "--strict");
});

test("shows domain errors and writes nothing", async ({ page, bank }) => {
  const before = bank.read(FILE);
  await page.goto(await bank.view("--edit"));
  await go(page, "#/n/FR-14");
  await page.getByRole("button", { name: "Rename" }).click();
  await page.getByLabel("New ID").fill("OBL-12");
  await page.getByRole("button", { name: "Preview rename" }).click();
  await expect(page.getByRole("dialog")).toContainText("rejected");
  await expect(page.getByRole("dialog")).toContainText("E-");
  await expect(page.getByRole("button", { name: "Write to working tree" })).toHaveCount(0);
  expect(bank.read(FILE)).toBe(before);
});

test("deletes a node after previewing its subtree and returns to the parent", async ({ page, bank }) => {
  const before = bank.read(FILE);
  await page.goto(await bank.view("--edit"));
  await go(page, "#/n/AC-FR-14-2");
  await page.getByRole("button", { name: "Delete", exact: true }).click();
  await page.getByRole("button", { name: "Preview deletion" }).click();
  await expect(page.getByTestId("diff")).toContainText("-  _std::docs::ac AC-FR-14-2 {");
  expect(bank.read(FILE)).toBe(before);
  await page.getByRole("button", { name: "Write to working tree" }).click();
  await expect(page.locator(card)).toHaveAttribute("data-id", "FR-14");
  expect(bank.read(FILE)).not.toContain("AC-FR-14-2");
  bank.run("check", "--json");
});

test("rejects deleting a node that is still referenced", async ({ page, bank }) => {
  const before = bank.read(FILE);
  await page.goto(await bank.view("--edit"));
  await go(page, "#/n/ADR.PRIV-2");
  await page.getByRole("button", { name: "Delete", exact: true }).click();
  await page.getByRole("button", { name: "Preview deletion" }).click();
  await expect(page.getByRole("dialog")).toContainText("rejected");
  await expect(page.getByRole("dialog")).toContainText("E-REF-NOT-FOUND");
  await expect(page.getByRole("button", { name: "Write to working tree" })).toHaveCount(0);
  expect(bank.read(FILE)).toBe(before);
});

test("keeps both edits after a conflict", async ({ page, bank }) => {
  await page.goto(await bank.view("--edit"));
  await go(page, "#/n/FR-14");
  await page.getByRole("button", { name: "Edit fields" }).click();
  await page.getByRole("textbox", { name: "title" }).fill("Mine");
  bank.apply([{ op: "set", id: "FR-14", field: "priority", value: { kind: "bare", value: "could" } }]);
  await page.getByRole("button", { name: "Preview changes" }).click();
  await expect(page.getByRole("dialog")).toContainText("nothing was written");
  await page.getByRole("button", { name: "Load current version and retry" }).click();
  await page.getByRole("button", { name: "Write to working tree" }).click();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Mine");
  expect(bank.read(FILE)).toContain("priority: could");
  expect(bank.read(FILE)).toContain('title: "Mine"');
});

test("creates, moves, flags and unflags", async ({ page, bank }) => {
  await page.goto(await bank.view("--edit"));
  const write = page.getByRole("button", { name: "Write to working tree" });
  await go(page, "#/n/FR-14");
  await page.getByRole("button", { name: "Add child" }).click();
  await page.getByLabel("ID", { exact: true }).fill("AC-FR-14-3");
  await page.getByRole("textbox", { name: "statement" }).fill("Given one, then two.");
  await page.getByRole("button", { name: "Preview creation" }).click();
  await write.click();
  await expect(page.locator(card)).toHaveAttribute("data-id", "AC-FR-14-3");

  await page.getByRole("button", { name: "Move", exact: true }).click();
  await page.getByLabel("Position").selectOption("start");
  await page.getByRole("button", { name: "Preview move" }).click();
  await write.click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  const text = bank.read(FILE);
  expect(text.indexOf("AC-FR-14-3")).toBeLessThan(text.indexOf("AC-FR-14-1"));

  await page.getByRole("button", { name: "Mark suspicious" }).click();
  await write.click();
  await expect(page.getByRole("button", { name: "Clear suspicious" })).toBeVisible();
  expect(bank.read(FILE)).toContain("_flag: suspicious");
  await go(page, "#/view/attention");
  await expect(page.getByRole("heading", { name: "Flagged (1)" })).toBeVisible();
  await go(page, "#/n/AC-FR-14-3");
  await page.getByRole("button", { name: "Clear suspicious" }).click();
  await write.click();
  await expect(page.getByRole("button", { name: "Mark suspicious" })).toBeVisible();
  expect(bank.read(FILE)).not.toContain("_flag");
});

test("the offline HTML works from file:// without network", async ({ page, demo }) => {
  const file = join(demo.root, "model.html");
  demo.run("export", "--html", file);
  const requests: string[] = [];
  page.on("request", (request) => requests.push(request.url()));
  await page.goto(pathToFileURL(file).href);
  await expect(page.getByTestId("provenance")).toContainText("static file");
  await go(page, "#/view/graph");
  await expect(page.locator(".graph")).toHaveAttribute("data-state", "ready");
  await expect(page.getByRole("button", { name: "Reload" })).toHaveCount(0);
  expect(requests.filter((url) => /^(http|ws)/.test(url))).toEqual([]);
});

import { expect, go, test } from "./support/dall";
import { at, card, visits } from "./support/page";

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
  const table = page.getByRole("region", { name: "Checks", exact: true });
  const row = (name: string) =>
    table
      .getByRole("row")
      .filter({ has: page.getByRole("rowheader", { name }) })
      .first();
  const check = page.getByTestId("check-card");
  // What fails comes first, and nothing is open until a row is chosen.
  await expect(table.getByRole("row").nth(1)).toContainText("owned: fails");
  await expect(row("owned")).toContainText("0 of 1");
  await expect(row("approved has ac")).toContainText("approved has ac: passes");
  await expect(page.getByRole("navigation", { name: "Views" }).getByRole("link", { name: "Checks" })).toContainText(
    "1",
  );
  await expect(check).toHaveCount(0);
  // Only the type with documents, not the standard one it comes from.
  await expect(table.getByRole("rowheader", { name: "approved has ac" })).toHaveCount(1);

  await row("approved has ac").getByRole("cell").last().click();
  await expect(check.getByRole("link", { name: "FR-07" })).toBeVisible();
  await row("owned").getByRole("link").click();
  await expect(row("owned")).toHaveAttribute("aria-current", "true");
  await expect(check).toContainText("Somebody answers for it");
  await expect(check).toContainText("must have owner");

  // Its documents open in the same place, and lead back to the check.
  await check.getByRole("link", { name: "PLEDGE-1" }).click();
  await expect(card(page, "PLEDGE-1")).toBeVisible();
  await expect(row("owned")).toHaveAttribute("aria-current", "true");
  await page.getByRole("link", { name: "Back to owned" }).click();
  await expect(check).toBeVisible();
  await page.getByRole("button", { name: "Close owned" }).click();
  await expect(check).toHaveCount(0);

  await table.getByRole("button", { name: "check", exact: true }).click();
  await expect(table.getByRole("row").nth(1)).toContainText("active is covered");
});

test("the card of a check tells apart what is met, missing and not asked yet", async ({ page, library }) => {
  library.write(
    "types/pledge.dall",
    "_type pledge {\n  _field status {\n    kind: enum\n    values: draft\n    values: active\n  }\n\n  _field owner {\n    kind: string\n  }\n\n  _check owned {\n    strategy: field\n    field: owner\n    when_field: status\n    when_value: active\n    severity: warning\n  }\n}\n",
  );
  const pledge = (id: string, status: string, owner?: string) => ({
    op: "create",
    type: "pledge",
    id,
    file: `${id}.dall`,
    fields: { status: { kind: "bare", value: status }, ...(owner ? { owner: { kind: "string", value: owner } } : {}) },
  });
  library.apply([pledge("P-DRAFT", "draft"), pledge("P-LATE", "active"), pledge("P-OWNED", "active", "Ana")]);
  await page.goto(await library.view());
  // The card of the type has its rules, and each leads to its documents.
  await go(page, "#/n/t%3Apledge");
  const type = page.getByRole("group", { name: "Checks" });
  await type.getByText("Checks", { exact: true }).click();
  await type.getByRole("link", { name: "owned" }).click();
  const check = page.getByTestId("check-card");
  for (const [heading, id] of [
    ["Fail (1)", "P-LATE"],
    ["Meet it (1)", "P-OWNED"],
    ["Does not apply yet (1)", "P-DRAFT"],
  ] as const) {
    const list = check.locator("section").filter({ has: page.getByRole("heading", { name: heading, exact: true }) });
    await expect(list.getByRole("link")).toHaveText([id]);
  }
});

test("the history is the same in Explore and Traceability", async ({ page, library }) => {
  await page.goto(await library.view());
  const view = (name: string) => page.getByRole("navigation", { name: "Views" }).getByRole("link", { name }).click();
  await expect(page.locator(".box").first()).toBeVisible();
  await go(page, "#/n/ADR-CARD-2");
  await go(page, "#/n/FR-07");
  // What was open in Explore becomes the start of the trace.
  await view("Traceability");
  await expect(page).toHaveURL(/#\/view\/trace\?from=FR-07/);
  await expect(page.getByRole("combobox", { name: "Start node" })).toHaveValue("FR-07");
  await expect(visits(page)).toHaveText(["FR-07", "ADR-CARD-2"]);
  // Another trace does not empty it, and its start is part of it.
  await go(page, "#/view/trace?from=OBL-07&depth=1");
  await expect(visits(page)).toHaveText(["OBL-07", "FR-07", "ADR-CARD-2"]);
  await go(page, "#/view/trace?from=BOOK-LOAN&depth=1");
  await expect(visits(page)).toHaveText(["BOOK-LOAN", "OBL-07", "FR-07", "ADR-CARD-2"]);
  // Out of reach, the trace goes on from what is pressed.
  await visits(page).nth(1).getByRole("link").click();
  await expect(page).toHaveURL(/view\/trace\?.*from=OBL-07/);
  await expect(at(page, "n:OBL-07")).toBeVisible();
  const all = ["OBL-07", "BOOK-LOAN", "FR-07", "ADR-CARD-2"];
  await expect(visits(page)).toHaveText(all);

  await view("Table");
  await view("Explore");
  await expect(visits(page)).toHaveText(all);
  // The card open in Explore is the current one; the other is seen in full too.
  await page.mouse.move(5, 5);
  await expect(visits(page).nth(2)).toHaveAttribute("aria-current", "true");
  await expect(visits(page).nth(2)).toHaveCSS("opacity", "1");
  await expect(visits(page).nth(3)).toHaveCSS("opacity", "1");
  await expect(page.locator(".box.open").filter({ has: card(page, "ADR-CARD-2") })).toHaveCSS("opacity", "1");
  // What was opened in a trace opens here too.
  await visits(page).nth(1).getByRole("link").click();
  await expect(page).toHaveURL(/#\/n\/BOOK-LOAN$/);
  await expect(card(page, "BOOK-LOAN")).toBeVisible();
});

test("the filters stay when going to another view, until they are cleared", async ({ page, library }) => {
  await page.goto(await library.view());
  const view = (name: string) => page.getByRole("navigation", { name: "Views" }).getByRole("link", { name }).click();
  const filter = page.getByRole("searchbox", { name: "Filter" });
  await filter.fill("AC-LOAN");
  await view("Traceability");
  await expect(page).not.toHaveURL(/from=/);
  await expect(filter).toHaveValue("AC-LOAN");
  await view("Table");
  await expect(filter).toHaveValue("AC-LOAN");
  await expect(page.getByRole("rowheader").filter({ hasText: "AC-LOAN-1" })).toBeVisible();
  await expect(page.getByRole("rowheader").filter({ hasText: "FR-07" })).toHaveCount(0);
  // Also through a view without filters.
  await view("Matrix");
  await view("Explore");
  await expect(filter).toHaveValue("AC-LOAN");
  await page.getByRole("button", { name: "Clear", exact: true }).click();
  await view("Table");
  await expect(filter).toHaveValue("");
  await expect(page.getByRole("rowheader").filter({ hasText: "FR-07" })).toBeVisible();
});

test("the options of a filter are searched, and a click outside closes them", async ({ page, library }) => {
  await page.goto(await library.view());
  const type = page.getByRole("button", { name: /^Type( \(\d+\))?$/ });
  const panel = page.getByRole("dialog", { name: "Type" });
  const option = (name: string | RegExp) => panel.getByRole("option", { name });
  await expect(page.locator(".box").first()).toBeVisible();
  await expect(page.getByRole("button", { name: "Folder", exact: true })).toHaveCount(0);

  // The canvases take the pointer for themselves.
  for (const outside of [".boxes", ".map"]) {
    await type.click();
    await expect(panel).toBeVisible();
    await page.locator(outside).click({ position: { x: 300, y: 500 } });
    await expect(panel).toHaveCount(0);
  }
  await type.click();
  // The search is ready to type.
  await expect(panel.getByRole("combobox")).toBeFocused();
  await page.keyboard.type("obligation");
  await expect(option(/^Obligation/)).toBeVisible();
  await expect(option(/^Architecture/)).toHaveCount(0);
  await page.keyboard.press("Enter");
  await expect(option(/^Obligation/)).toHaveAttribute("aria-checked", "true");
  await expect(page).toHaveURL(/kind=_std%3A%3Adocs%3A%3Aobligation/);
  // The list stays open to choose more.
  await panel.getByRole("combobox").fill("library::fr");
  await option(/^Functional requirement/).click();
  await page.keyboard.press("Escape");
  await expect(panel).toHaveCount(0);
  await expect(type).toHaveText("Type (2)");
  await page.getByRole("navigation", { name: "Views" }).getByRole("link", { name: "Table" }).click();
  await expect(page.getByRole("rowheader")).toHaveText(["OBL-07", "FR-07"]);
  await type.click();
  await option(/^Functional requirement/).click();
  await page.getByRole("heading", { name: "Table" }).click();
  await expect(panel).toHaveCount(0);
  await expect(page.getByRole("rowheader")).toHaveText(["OBL-07"]);
  await page.getByRole("button", { name: "Clear", exact: true }).click();

  // A field is asked for by its name, in every type.
  await page.getByRole("button", { name: "Field", exact: true }).click();
  await expect(page.getByRole("dialog", { name: "Field" }).getByRole("combobox")).toBeFocused();
  await page.keyboard.type("priority");
  await page.keyboard.press("Enter");
  await page.keyboard.press("Escape");
  await expect(page).toHaveURL(/field=priority/);
  await expect(page.getByRole("rowheader")).toHaveText(["FR-07"]);
});

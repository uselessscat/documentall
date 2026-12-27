import { expect, go, test } from "./support/dall";
import { card, deafen, edit, FILE, saveButton, title, writeButton } from "./support/page";

test("saves at once, without a dialog", async ({ page, library }) => {
  await page.goto(await library.view("--edit"));
  await edit(page, "Require a valid card");
  // Somebody else is editing another node meanwhile.
  const listen = await deafen(page);
  library.apply([{ op: "set", id: "AC-LOAN-1", field: "statement", value: { kind: "prose", value: "Other." } }]);
  const request = page.waitForRequest("**/api/ops");
  await saveButton(page).click();
  const { ops, dry_run } = (await request).postDataJSON() as { ops: { expect_hash: string }[]; dry_run: boolean };
  expect(dry_run).toBe(false);
  expect(ops).toEqual([expect.objectContaining({ expect_hash: expect.stringMatching(/^h1_/) })]);
  await listen();
  await expect(page.getByText("Written: requirements/FR-07.dall")).toBeVisible();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(title(page)).toHaveCount(0);
  await expect(card(page, "FR-07").getByRole("group", { name: "Fields" })).toContainText("Require a valid card");
  expect(library.read(FILE)).toContain('title: "Require a valid card"');
  expect(library.read(FILE)).toContain("Other.");
});

test("previews on request and writes only on confirmation", async ({ page, library }) => {
  const before = library.read(FILE);
  await page.goto(await library.view("--edit"));
  expect(page.url()).not.toContain("token");
  await go(page, "#/n/FR-07");
  await page.getByRole("button", { name: "Edit fields" }).click();
  await page.getByRole("textbox", { name: "title" }).fill("Require a valid card");
  await page.getByRole("button", { name: "Preview changes" }).click();
  await expect(page.getByTestId("diff")).toContainText('+  title: "Require a valid card"');
  expect(library.read(FILE)).toBe(before);

  await page.getByRole("button", { name: "Write to working tree" }).click();
  await expect(card(page, "FR-07").getByRole("group", { name: "Fields" })).toContainText("Require a valid card");
  expect(library.read(FILE)).toContain('title: "Require a valid card"');

  // Writing never acknowledges; that is a separate, explicit action.
  await expect(card(page, "FR-07")).toContainText("ack stale");
  await page.getByRole("button", { name: "Acknowledge as read" }).click();
  await expect(card(page, "FR-07")).toContainText("ack ok");
  library.run("check", "--strict");
});

test("acknowledging names the mentions that are only text", async ({ page, library }) => {
  await page.goto(await library.view("--edit"));
  await go(page, "#/n/FR-07");
  await page.getByRole("button", { name: "Edit fields" }).click();
  await page.getByRole("textbox", { name: "title" }).fill("Asked by @someone");
  await page.getByRole("button", { name: "Preview changes" }).click();
  await writeButton(page).click();
  await expect(card(page, "FR-07")).toContainText("ack stale");
  await page.getByRole("button", { name: "Acknowledge with @someone as text" }).click();
  await expect(card(page, "FR-07")).toContainText("ack ok");
  library.run("check", "--strict");
});

test("shows domain errors and writes nothing", async ({ page, library }) => {
  const before = library.read(FILE);
  await page.goto(await library.view("--edit"));
  await go(page, "#/n/FR-07");
  await page.getByRole("button", { name: "Rename" }).click();
  await page.getByLabel("New ID").fill("OBL-07");
  await page.getByRole("button", { name: "Preview rename" }).click();
  await expect(page.getByRole("dialog")).toContainText("rejected");
  await expect(page.getByRole("dialog")).toContainText("E-");
  await expect(page.getByRole("button", { name: "Write to working tree" })).toHaveCount(0);
  expect(library.read(FILE)).toBe(before);
});

test("deletes a node after previewing its subtree and returns to the parent", async ({ page, library }) => {
  const before = library.read(FILE);
  await page.goto(await library.view("--edit"));
  await go(page, "#/n/AC-LOAN-2");
  await page.getByRole("button", { name: "Delete", exact: true }).click();
  await page.getByRole("button", { name: "Preview deletion" }).click();
  await expect(page.getByTestId("diff")).toContainText("-  _std::docs::ac AC-LOAN-2 {");
  expect(library.read(FILE)).toBe(before);
  await page.getByRole("button", { name: "Write to working tree" }).click();
  await expect(card(page, "FR-07")).toHaveAttribute("data-id", "FR-07");
  expect(library.read(FILE)).not.toContain("AC-LOAN-2");
  library.run("check", "--json");
});

test("rejects deleting a node that is still referenced", async ({ page, library }) => {
  const before = library.read(FILE);
  await page.goto(await library.view("--edit"));
  await go(page, "#/n/ADR-CARD-2");
  await page.getByRole("button", { name: "Delete", exact: true }).click();
  await page.getByRole("button", { name: "Preview deletion" }).click();
  await expect(page.getByRole("dialog")).toContainText("rejected");
  await expect(page.getByRole("dialog")).toContainText("E-REF-NOT-FOUND");
  await expect(page.getByRole("button", { name: "Write to working tree" })).toHaveCount(0);
  expect(library.read(FILE)).toBe(before);
});

test("a created node keeps the identity that was previewed", async ({ page, library }) => {
  await page.goto(await library.view("--edit"));
  await go(page, "#/n/FR-07");
  await page.getByRole("button", { name: "Add child" }).click();
  await page.getByLabel("ID", { exact: true }).fill("AC-LOAN-3");
  await page.getByRole("textbox", { name: "statement" }).fill("Given one, then two.");
  await page.getByRole("button", { name: "Preview creation" }).click();
  const nid = /\+\s+_nid: (n_\w+)/.exec(await page.getByTestId("diff").innerText())?.[1];
  expect(nid).toBeTruthy();
  await writeButton(page).click();
  await expect(card(page, "AC-LOAN-3")).toBeVisible();
  expect(library.read(FILE)).toContain(`_nid: ${nid}`);
});

test("creates, moves, flags and unflags", async ({ page, library }) => {
  await page.goto(await library.view("--edit"));
  await go(page, "#/n/FR-07");
  await page.getByRole("button", { name: "Add child" }).click();
  await page.getByLabel("ID", { exact: true }).fill("AC-LOAN-3");
  await page.getByRole("textbox", { name: "statement" }).fill("Given one, then two.");
  await page.getByRole("button", { name: "Create", exact: true }).click();
  await expect(card(page, "AC-LOAN-3")).toBeVisible();

  const child = card(page, "AC-LOAN-3");
  await child.getByRole("button", { name: "Move", exact: true }).click();
  await page.getByLabel("Position").selectOption("start");
  await page.getByLabel("Keep as a separate root").check();
  await page.getByRole("button", { name: "Move here" }).click();
  await expect(page.getByLabel("Position")).toHaveCount(0);
  const text = library.read(FILE);
  expect(text).toContain("_child: @AC-LOAN-3");
  expect(text.indexOf("AC-LOAN-3")).toBeLessThan(text.indexOf("AC-LOAN-1"));

  await child.getByRole("button", { name: "Mark suspicious" }).click();
  await expect(child.getByRole("button", { name: "Clear suspicious" })).toBeVisible();
  expect(library.read(FILE)).toContain("_flag: suspicious");
  await go(page, "#/view/table?attention=flagged");
  await expect(page.locator("tbody tr").filter({ hasText: "AC-LOAN-3" })).toContainText("flagged");
  await go(page, "#/n/AC-LOAN-3");
  await child.getByRole("button", { name: "Clear suspicious" }).click();
  await expect(child.getByRole("button", { name: "Mark suspicious" })).toBeVisible();
  expect(library.read(FILE)).not.toContain("_flag");
});

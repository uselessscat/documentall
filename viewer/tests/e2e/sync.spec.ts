import { expect, go, test } from "./support/dall";
import { card, could, deafen, edit, FILE, retryButton, saveButton, setTitle, title, writeButton } from "./support/page";

test("saves over the current model after a conflict and keeps both edits", async ({ page, library }) => {
  await page.goto(await library.view("--edit"));
  await edit(page, "Mine");
  const listen = await deafen(page);
  library.apply(could);
  await saveButton(page).click();
  await expect(page.getByRole("dialog")).toContainText("nothing was written");
  expect(library.read(FILE)).not.toContain("Mine");
  await listen();
  await retryButton(page).click();
  await expect(card(page, "FR-07").getByRole("group", { name: "Fields" })).toContainText("Mine");
  expect(library.read(FILE)).toContain("priority: could");
  expect(library.read(FILE)).toContain('title: "Mine"');
});

test("saving never overwrites what the page did not show", async ({ page, library }) => {
  await page.goto(await library.view("--edit"));
  await edit(page, "Mine");
  const listen = await deafen(page);
  library.apply(setTitle("Theirs"));
  await saveButton(page).click();
  await expect(page.getByRole("dialog")).toContainText("nothing was written");
  await listen();
  await retryButton(page).click();
  // The same field: back to the form to decide.
  const conflict = page.getByRole("alert", { name: "title also changed on disk" });
  await expect(conflict).toContainText("Theirs");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(saveButton(page)).toBeDisabled();
  expect(library.read(FILE)).toContain('title: "Theirs"');
  await conflict.getByRole("button", { name: "Keep mine" }).click();
  await saveButton(page).click();
  await expect(title(page)).toHaveCount(0);
  expect(library.read(FILE)).toContain('title: "Mine"');
});

test("saving again after an answer that never came does not write twice", async ({ page, library }) => {
  await page.goto(await library.view("--edit"));
  await edit(page, "Mine");
  // It is written, but the answer is lost.
  await page.route("**/api/ops", async (route) => {
    await route.fetch();
    await route.abort();
  });
  const listen = await deafen(page);
  await saveButton(page).click();
  await expect(page.getByRole("dialog")).toContainText("may or may not have been written");
  await page.unroute("**/api/ops");
  await listen();
  const text = library.read(FILE);
  expect(text).toContain('title: "Mine"');
  await page.getByRole("button", { name: "Try again" }).click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(card(page, "FR-07").getByRole("group", { name: "Fields" })).toContainText("Mine");
  expect(library.read(FILE)).toBe(text);
});

test("two tabs follow the files, in the state each one is in", async ({ page, context, library }) => {
  const url = await library.view("--edit");
  await page.goto(url);
  const other = await context.newPage();
  await other.goto(url);
  await go(page, "#/n/FR-07");
  await expect(card(page, "FR-07")).toBeVisible();
  await go(other, "#/view/table?q=FR-07&sort=id");
  const row = other.locator("tbody tr").filter({ has: other.getByRole("rowheader", { name: "FR-07", exact: true }) });
  await row.click();
  const side = card(other, "FR-07");
  await expect(side).toContainText("Require a library card");
  await page.waitForTimeout(700);
  const place = await page.locator(".boxes .svelte-flow__viewport").getAttribute("style");
  // Unchanged files are answered without a body.
  expect((await page.waitForResponse("**/api/model")).status()).toBe(304);

  library.apply(setTitle("From the CLI"));
  await expect(card(page, "FR-07").getByRole("group", { name: "Fields" })).toContainText("From the CLI", {
    timeout: 4000,
  });
  await expect(side).toContainText("From the CLI", { timeout: 4000 });
  expect(other.url()).toContain("#/view/table?q=FR-07&sort=id");
  expect(await page.locator(".boxes .svelte-flow__viewport").getAttribute("style")).toBe(place);

  // A folded card stays folded.
  await page.getByRole("button", { name: "Fold FR-07" }).click();
  library.apply(setTitle("Folded"));
  await expect(side).toContainText("Folded", { timeout: 4000 });
  await expect(card(page, "FR-07")).toHaveCount(0);

  // What one tab writes shows in the other.
  await page.locator(".box.current .face").click();
  await expect(card(page, "FR-07").getByRole("group", { name: "Fields" })).toContainText("Folded", { timeout: 4000 });
  await page.getByRole("button", { name: "Edit fields" }).click();
  await title(page).fill("From the other tab");
  await page.getByRole("button", { name: "Preview changes" }).click();
  await writeButton(page).click();
  await expect(side).toContainText("From the other tab", { timeout: 4000 });
});

test("a broken file leaves the last valid model on screen", async ({ page, library }) => {
  await page.goto(await library.view());
  await go(page, "#/n/FR-07");
  await expect(card(page, "FR-07")).toBeVisible();
  const text = library.read(FILE);
  library.write(FILE, "library::fr FR-07 {");
  await expect(page.getByRole("alert")).toContainText(FILE, { timeout: 4000 });
  await expect(page.getByTestId("sync")).toHaveText("problems on disk");
  await expect(card(page, "FR-07")).toContainText("Require a library card");
  library.write(FILE, text);
  await expect(page.getByRole("alert")).toHaveCount(0, { timeout: 4000 });
  await expect(page.getByTestId("sync")).toHaveText("live");
});

test("a draft follows other fields while typing", async ({ page, library }) => {
  await page.goto(await library.view("--edit"));
  await edit(page, "Mine");
  await title(page).press("End");
  library.apply(could);
  const priority = page.getByRole("combobox", { name: "priority" });
  await expect(priority).toHaveValue("could", { timeout: 4000 });
  // Neither the text, nor the focus, nor the caret moved.
  await page.keyboard.type(" and more");
  await expect(title(page)).toHaveValue("Mine and more");
  await page.getByRole("button", { name: "Preview changes" }).click();
  await expect(page.getByTestId("diff")).not.toContainText("priority: must");
  await writeButton(page).click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  expect(library.read(FILE)).toContain("priority: could");
  expect(library.read(FILE)).toContain('title: "Mine and more"');
});

test("two changes of one field need a decision", async ({ page, context, library }) => {
  const url = await library.view("--edit");
  await page.goto(url);
  const other = await context.newPage();
  await other.goto(url);
  for (const [tab, text] of [
    [page, "Mine"],
    [other, "Theirs"],
  ] as const)
    await edit(tab, text);
  await other.getByRole("button", { name: "Preview changes" }).click();
  await writeButton(other).click();
  await expect(other.getByRole("dialog")).toHaveCount(0);

  const conflict = page.getByRole("alert", { name: "title also changed on disk" });
  await expect(conflict).toContainText("Theirs", { timeout: 4000 });
  await expect(title(page)).toHaveValue("Mine");
  const preview = page.getByRole("button", { name: "Preview changes" });
  await expect(preview).toBeDisabled();
  await conflict.getByRole("button", { name: "Keep mine" }).click();
  await preview.click();
  await expect(page.getByTestId("diff")).toContainText('-  title: "Theirs"');
  await writeButton(page).click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  expect(library.read(FILE)).toContain('title: "Mine"');

  await edit(page, "Mine again");
  library.apply(setTitle("Theirs again"));
  await conflict.getByRole("button", { name: "Use the one on disk" }).click({ timeout: 4000 });
  await expect(title(page)).toHaveValue("Theirs again");
  await expect(preview).toBeDisabled();
});

test("a change after the preview needs another preview", async ({ page, library }) => {
  await page.goto(await library.view("--edit"));
  await edit(page, "Mine");
  await page.getByRole("button", { name: "Preview changes" }).click();
  await expect(writeButton(page)).toBeVisible();
  // The page notices by itself...
  library.apply(could);
  await expect(page.getByRole("dialog")).toContainText("changed after this preview", { timeout: 4000 });
  await expect(writeButton(page)).toHaveCount(0);
  expect(library.read(FILE)).not.toContain("Mine");
  await retryButton(page).click();
  await expect(writeButton(page)).toBeVisible();
  // ...and the server does when the page could not.
  const listen = await deafen(page);
  library.apply(setTitle("Theirs"));
  await writeButton(page).click();
  await expect(page.getByRole("dialog")).toContainText("nothing was written");
  expect(library.read(FILE)).toContain('title: "Theirs"');
  await listen();
  await retryButton(page).click();
  // The same field: back to the form to decide.
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(page.getByRole("alert", { name: "title also changed on disk" })).toContainText("Theirs");
});

test("a write is not repeated when only loading it failed", async ({ page, library }) => {
  await page.goto(await library.view("--edit"));
  await edit(page, "Mine");
  await page.getByRole("button", { name: "Preview changes" }).click();
  await expect(writeButton(page)).toBeVisible();
  const writes: string[] = [];
  page.on("request", (request) => {
    if (request.method() === "POST") writes.push(new URL(request.url()).pathname);
  });
  await page.route("**/api/model", (route) => route.abort());
  await writeButton(page).click();
  await expect(page.getByRole("alert")).toContainText("Saved to disk.");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  expect(library.read(FILE)).toContain('title: "Mine"');
  await page.unroute("**/api/model");
  await page.getByRole("button", { name: "Retry loading" }).click();
  await expect(card(page, "FR-07").getByRole("group", { name: "Fields" })).toContainText("Mine");
  await expect(page.getByRole("alert")).toHaveCount(0);
  expect(writes).toEqual([expect.stringMatching(/^\/api\/changes\/[0-9a-f]+\/confirm$/)]);
});

test("a draft outlives the name and even the node it belongs to", async ({ page, library }) => {
  await page.goto(await library.view("--edit"));
  await edit(page, "Mine");
  library.apply([{ op: "rename", id: "FR-07", new_id: "FR-08" }]);
  await expect(card(page, "FR-08")).toBeVisible({ timeout: 4000 });
  await expect(page).toHaveURL(/#\/n\/FR-08$/);
  await expect(card(page, "FR-08").getByRole("textbox", { name: "title" })).toHaveValue("Mine");

  const text = library.read(FILE);
  library.apply([{ op: "delete", id: "FR-08" }]);
  const kept = page.getByRole("region", { name: "Draft of FR-08" });
  await expect(kept).toContainText("no longer in the model", { timeout: 4000 });
  await expect(title(page)).toHaveValue("Mine");
  await expect(kept.getByRole("button", { name: "Preview changes" })).toBeDisabled();
  // Restored, the draft goes back to its card and can be written.
  library.write(FILE, text);
  await expect(kept).toHaveCount(0, { timeout: 4000 });
  await card(page, "FR-08").getByRole("button", { name: "Preview changes" }).click();
  await writeButton(page).click();
  await expect(card(page, "FR-08").getByRole("group", { name: "Fields" })).toContainText("Mine");
  expect(library.read(FILE)).toContain('title: "Mine"');
});

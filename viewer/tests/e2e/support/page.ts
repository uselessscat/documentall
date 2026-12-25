// Names and gestures the scenarios repeat.

import type { Page } from "@playwright/test";
import { go } from "./dall";

export const FILE = "requirements/FR-07.dall";
export const FR = "t:library::fr";
export const AC = `${FR}/t:_std::docs::ac`;
export const at = (page: Page, key: string) => page.locator(`.box[data-key="${key}"]`);
export const layer = (page: Page, name: string) => page.getByRole("group", { name: "Show" }).getByRole("button", { name });
export const card = (page: Page, id: string) => page.locator(`[data-testid=node-card][data-id="${id}"]`);
export const symbol = (page: Page, id: string) => page.locator(`.graph .svelte-flow__node[data-id="${id}"]`);
export const visits = (page: Page) => page.getByRole("navigation", { name: "History" }).getByRole("listitem");

export const title = (page: Page) => page.getByRole("textbox", { name: "title" });
export const setField = (field: string, value: { kind: string; text?: string; value?: string }) => [
  { op: "set", id: "FR-07", field, value },
];
export const setTitle = (text: string) => setField("title", { kind: "string", text });
export const could = setField("priority", { kind: "bare", value: "could" });
export const saveButton = (page: Page) => page.getByRole("button", { name: "Save", exact: true });
export const writeButton = (page: Page) => page.getByRole("button", { name: "Write to working tree" });
export const retryButton = (page: Page) => page.getByRole("button", { name: "Load current version and retry" });

export async function edit(page: Page, text: string): Promise<void> {
  await go(page, "#/n/FR-07");
  await page.getByRole("button", { name: "Edit fields" }).click();
  await title(page).fill(text);
}
/** Leave the page without news from the disk, to act before it notices. */
export async function deafen(page: Page): Promise<() => Promise<void>> {
  const held = page.waitForRequest("**/api/model");
  await page.route("**/api/model", () => {});
  await held;
  return () => page.unroute("**/api/model");
}

// Names and gestures the scenarios repeat.

import { expect, type Page } from "@playwright/test";
import type Sigma from "sigma";
import { go } from "./dall";

export const FILE = "requirements/FR-07.dall";
export const FR = "t:library::fr";
export const AC = `${FR}/t:_std::docs::ac`;
export const at = (page: Page, key: string) => page.locator(`.box[data-key="${key}"]`);
export const layer = (page: Page, name: string) =>
  page.getByRole("group", { name: "Show" }).getByRole("button", { name });
export const card = (page: Page, id: string) => page.locator(`[data-testid=node-card][data-id="${id}"]`);
/** A node in the list that says what the graph shows. */
export const symbol = (page: Page, id: string) => page.locator(`.graph li[data-id="${id}"]`);

export interface Drawn {
  /** Its middle, in the page. */
  x: number;
  y: number;
  /** Its middle, in the drawing: the camera does not change it. */
  place: { x: number; y: number };
  strength: number;
  /** What is read of its name. */
  label: string;
  depth: string;
  color: string;
}
/** What the graph draws, read from its renderer: a canvas has no elements. */
export async function drawn(page: Page): Promise<Record<string, Drawn>> {
  return page.locator(".graph-stage").evaluate((stage) => {
    const { sigma, names } = stage as unknown as { sigma: Sigma; names: { read: (id: string) => string } };
    const { left, top } = stage.getBoundingClientRect();
    return Object.fromEntries(
      sigma.getGraph().mapNodes((id, look) => {
        const at = sigma.graphToViewport({ x: look["x"] as number, y: look["y"] as number });
        const { depth } = sigma.getNodeDisplayData(id)!;
        return [
          id,
          {
            x: left + at.x,
            y: top + at.y,
            place: { x: look["x"] as number, y: -(look["y"] as number) },
            strength: look["strength"] as number,
            label: names.read(id),
            depth,
            color: look["color"] as string,
          },
        ];
      }),
    );
  });
}
export async function node(page: Page, id: string): Promise<Drawn> {
  await expect(symbol(page, id)).toHaveCount(1);
  const found = (await drawn(page))[id];
  if (!found) throw new Error(`${id} is not drawn`);
  return found;
}
export const lines = (page: Page) =>
  page.locator(".graph-stage").evaluate((stage) => {
    const { sigma } = stage as unknown as { sigma: Sigma };
    return sigma.getGraph().mapEdges((key, look) => {
      const { depth, label } = sigma.getEdgeDisplayData(key)!;
      return { key, depth, label, opacity: look["opacity"] as number };
    });
  });
/** How much is painted at each point of the way between two nodes, as seen on screen. */
export async function inked(page: Page, from: string, to: string, start: number, end: number): Promise<number[]> {
  const [a, b] = [await node(page, from), await node(page, to)];
  const image = [...(await page.screenshot())];
  return page.evaluate(
    async ({ image, a, b, start, end }) => {
      const bitmap = await createImageBitmap(new Blob([new Uint8Array(image)]));
      const context = new OffscreenCanvas(bitmap.width, bitmap.height).getContext("2d")!;
      context.drawImage(bitmap, 0, 0);
      const count = Math.round(Math.hypot(b.x - a.x, b.y - a.y) * (end - start));
      return Array.from({ length: count }, (_, index) => {
        const part = start + ((end - start) * index) / count;
        const [x, y] = [a.x + (b.x - a.x) * part, a.y + (b.y - a.y) * part];
        // Drawn thin and aslant, a line shares its ink among the pixels around it.
        const { data } = context.getImageData(Math.floor(x) - 1, Math.floor(y) - 1, 3, 3);
        let ink = 0;
        for (let at = 0; at < data.length; at += 4) ink += 255 - Math.min(data[at]!, data[at + 1]!, data[at + 2]!);
        return ink;
      });
    },
    { image, a, b, start, end },
  );
}
export const zoomOf = async (page: Page) => Number(await page.locator(".graph").getAttribute("data-zoom"));
/** Until nothing moves: neither the nodes nor the camera. */
export async function still(page: Page): Promise<void> {
  let last = "";
  await expect
    .poll(
      async () => {
        const before = last;
        last = JSON.stringify(await drawn(page));
        return last === before && (await page.locator(".graph").getAttribute("aria-busy")) === "false";
      },
      { intervals: [120], timeout: 10_000 },
    )
    .toBe(true);
}
export async function point(page: Page, id: string): Promise<void> {
  await still(page);
  const { x, y } = await node(page, id);
  await page.mouse.move(x, y);
  // The graph learns what is under the pointer from the GPU, a moment later.
  await expect.poll(async () => (await node(page, id)).depth).toBe("pointed");
}
export async function press(page: Page, id: string, button: "left" | "right" = "left"): Promise<void> {
  await point(page, id);
  await page.mouse.down({ button });
  await page.mouse.up({ button });
}
/** Whether its symbol is within the canvas. */
export async function inSight(page: Page, id: string): Promise<boolean> {
  const [{ x, y }, area] = [await node(page, id), await page.locator(".graph-stage").boundingBox()];
  return !!area && x > area.x && x < area.x + area.width && y > area.y && y < area.y + area.height;
}
/** Take a node by hand, also while it moves; it is not dropped yet. */
export async function drag(page: Page, id: string, dx: number, dy: number): Promise<{ x: number; y: number }> {
  const pointer = { x: 0, y: 0 };
  await expect(async () => {
    const { x, y } = await node(page, id);
    await page.mouse.move(x, y);
    await page.mouse.down();
    await page.mouse.move(x + 1, y + 1);
    const taken = await page.locator(".graph-stage").evaluate((stage, id) => {
      const { sigma } = stage as unknown as { sigma: Sigma };
      return sigma.getNodeState(id).isDragged;
    }, id);
    if (taken) {
      Object.assign(pointer, { x: x + dx, y: y + dy });
      return page.mouse.move(pointer.x, pointer.y, { steps: 12 });
    }
    await page.mouse.up();
    throw new Error(`${id} got away`);
  }).toPass({ intervals: [50], timeout: 4000 });
  return pointer;
}

export const visits = (page: Page) => page.getByRole("navigation", { name: "History" }).getByRole("listitem");

export const title = (page: Page) => page.getByRole("textbox", { name: "title" });
export const setField = (field: string, value: { kind: string; value: string }) => [
  { op: "set", id: "FR-07", field, value },
];
export const setTitle = (value: string) => setField("title", { kind: "string", value });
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

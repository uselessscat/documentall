import { test as base, expect, type Page } from "@playwright/test";
import { execFileSync, spawn } from "node:child_process";
import { cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const REPO = fileURLToPath(new URL("../../../../", import.meta.url));
const DALL = process.env.DALL_BIN ?? join(REPO, "target/debug/dall");

export class Project {
  readonly root = mkdtempSync(join(tmpdir(), "dall-e2e-"));
  private readonly stops: (() => void)[] = [];

  constructor(example: string) {
    cpSync(join(REPO, "tests/fixtures/projects", example), this.root, { recursive: true });
  }
  read(file: string): string {
    return readFileSync(join(this.root, file), "utf8");
  }
  write(file: string, text: string): void {
    writeFileSync(join(this.root, file), text);
  }
  run(...args: string[]): string {
    return execFileSync(DALL, ["--root", this.root, ...args], { encoding: "utf8" });
  }
  /** Apply operations behind the viewer's back. */
  apply(ops: unknown[]): void {
    const file = join(this.root, "ops.json");
    writeFileSync(file, JSON.stringify({ ops }));
    this.run("apply", "--ops", "ops.json", "--write");
    rmSync(file);
  }
  async view(...args: string[]): Promise<string> {
    const child = spawn(DALL, ["--root", this.root, "--json", "view", "--no-open", ...args]);
    this.stops.push(() => child.kill());
    const line = await new Promise<string>((resolve, reject) => {
      child.stdout.once("data", (data: Buffer) => resolve(data.toString()));
      child.once("exit", () => reject(new Error("dall view stopped")));
    });
    return (JSON.parse(line) as { data: { url: string } }).data.url;
  }
  dispose(): void {
    for (const stop of this.stops) stop();
    rmSync(this.root, { recursive: true, force: true });
  }
}

/** `library` is a disposable copy; any page error or CSP violation fails the test. */
export const test = base.extend<{ library: Project; demo: Project }>({
  library: async ({}, use) => {
    const project = new Project("library");
    await use(project);
    project.dispose();
  },
  demo: async ({}, use) => {
    const project = new Project("demo");
    await use(project);
    project.dispose();
  },
  page: async ({ page }, use) => {
    const problems: string[] = [];
    page.on("pageerror", (error) => problems.push(error.message));
    page.on("console", (message) => {
      // Rejected requests are part of some scenarios and shown in the UI.
      if (message.type() === "error" && !message.text().startsWith("Failed to load resource")) {
        problems.push(message.text());
      }
    });
    await use(page);
    expect(problems).toEqual([]);
  },
});

export async function go(page: Page, hash: string): Promise<void> {
  // Until the page has read the address: what comes next acts on the new view.
  await page.evaluate(
    (next) =>
      new Promise<void>((done) => {
        const before = location.hash;
        addEventListener("hashchange", () => done(), { once: true });
        location.hash = next;
        if (location.hash === before) done();
      }),
    hash,
  );
}

export { expect };

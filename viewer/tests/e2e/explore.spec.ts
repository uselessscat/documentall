import { expect, go, test } from "./support/dall";
import { AC, at, card, FR, layer, node, press, symbol, visits } from "./support/page";

test("opens types, instances and references as connected boxes", async ({ page, library }) => {
  const methods = new Set<string>();
  page.on("request", (request) => methods.add(request.method()));
  await page.goto(await library.view());
  await expect(page.getByTestId("provenance")).toContainText("read-only");
  // Nothing is open at first, on either side.
  await expect(page.locator(".box.open")).toHaveCount(0);
  await expect(symbol(page, "FR-07")).toHaveCount(0);
  await expect(at(page, FR)).toContainText("Functional requirement");
  await at(page, FR).locator(".face").click();
  // A type opens as a node does: its card, and what it holds next to it.
  await expect(card(page, FR).getByRole("group", { name: "Fields" })).toContainText("prose · required");
  await expect(at(page, AC)).toBeVisible();
  await expect(symbol(page, "FR-07")).toBeVisible();
  await page.locator('.box[data-key="t:library::fr/n:FR-07"] .face').click();
  await expect(card(page, "FR-07")).toContainText("Require a library card");
  await expect(page.getByRole("button", { name: "Edit fields" })).toHaveCount(0);

  await card(page, "FR-07").getByTestId("outgoing").getByRole("link", { name: "BOOK-LOAN" }).click();
  await expect(card(page, "BOOK-LOAN")).toBeVisible();
  await expect(page.locator(".box.current")).toHaveAttribute("data-key", "t:library::fr/n:FR-07/n:BOOK-LOAN");
  // The previous card stays open.
  await expect(page.locator(".box.open").filter({ has: card(page, "FR-07") })).toContainText("Require a library card");
  await page.goBack();
  await expect(page.locator(".box.current")).toHaveAttribute("data-key", "t:library::fr/n:FR-07");
  expect([...methods]).toEqual(["GET"]);
});

test("what was opened before is seen in full, and selecting it again makes it current", async ({ page, library }) => {
  // Wide enough to see both cards.
  await page.setViewportSize({ width: 2200, height: 950 });
  await page.goto(await library.view());
  const box = (id: string) => page.locator(".box.open").filter({ has: card(page, id) });
  const alive = async (id: string, other: string) => {
    await page.mouse.move(5, 5);
    await expect(box(id)).toHaveClass(/current/);
    await expect(box(id)).toHaveCSS("opacity", "1");
    await expect(box(other)).not.toHaveClass(/current/);
    await expect(box(other)).toHaveCSS("opacity", "1");
    for (const each of [id, other]) await expect.poll(async () => (await node(page, each)).strength).toBe(1);
  };
  await go(page, "#/n/FR-07");
  await expect(card(page, "FR-07")).toBeVisible();
  await go(page, "#/n/ADR-CARD-2");
  await alive("ADR-CARD-2", "FR-07");
  // On the card itself, in the graph, and through a link of the other card.
  await card(page, "FR-07").getByRole("heading", { level: 2 }).click();
  await alive("FR-07", "ADR-CARD-2");
  await press(page, "ADR-CARD-2");
  await alive("ADR-CARD-2", "FR-07");
  await card(page, "ADR-CARD-2").getByRole("link", { name: "FR-07", exact: true }).first().click();
  await alive("FR-07", "ADR-CARD-2");
  await card(page, "ADR-CARD-2")
    .getByRole("group", { name: "Fields" })
    .locator("dt")
    .first()
    .click({ position: { x: 5, y: 5 } });
  await alive("ADR-CARD-2", "FR-07");
});

test("searches, folds, closes and restores", async ({ page, library }) => {
  await page.goto(await library.view());
  await expect(page.locator(".box").first()).toBeVisible();
  await page.keyboard.press("Control+k");
  await page.getByRole("combobox", { name: "Go to" }).fill("libary card");
  const results = page.getByRole("listbox", { name: "Results" }).getByRole("option");
  await expect(results.first()).toContainText("Similar");
  await expect(results.last()).toContainText("Related");
  await page.getByRole("combobox", { name: "Go to" }).fill("library card");
  await page.keyboard.press("Enter");
  await expect(card(page, "FR-07")).toBeVisible();
  await expect(symbol(page, "AC-LOAN-1")).toBeVisible();
  await page.getByRole("button", { name: "Fold FR-07" }).click();
  await expect(card(page, "FR-07")).toHaveCount(0);
  await expect(symbol(page, "AC-LOAN-1")).toHaveCount(0);
  await expect(symbol(page, "FR-07")).toBeVisible();
  await page.locator(".box.current .face").click();

  // Closing a box that was never opened also takes it out of the graph.
  await page.getByRole("button", { name: "Close AC-LOAN-1" }).click();
  await expect(symbol(page, "AC-LOAN-1")).toHaveCount(0);
  await page.getByRole("button", { name: "Restore closed (1)" }).click();
  await expect(symbol(page, "AC-LOAN-1")).toBeVisible();
  await page.locator(".box.current").getByRole("button", { name: "Close FR-07" }).click();
  await expect(page.locator(".box.current")).toHaveCount(0);
  await expect(symbol(page, "FR-07")).toHaveCount(0);
  await page.getByRole("button", { name: "Start over" }).click();
  await expect(page.getByRole("button", { name: /Restore closed/ })).toHaveCount(0);
});

test("shows closed boxes without restoring all", async ({ page, library }) => {
  await page.goto(await library.view());
  await go(page, "#/n/FR-07");
  await expect(card(page, "FR-07")).toBeVisible();
  await page.getByRole("button", { name: "Close AC-LOAN-1", exact: true }).click();
  await page.getByRole("button", { name: "Close AC-LOAN-2", exact: true }).click();
  await expect(symbol(page, "AC-LOAN-1")).toHaveCount(0);
  await expect(symbol(page, "AC-LOAN-2")).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Restore closed (2)" })).toBeVisible();
  const toggle = page.locator(".boxes").getByRole("button", { name: "Show closed (2)" });
  await expect(toggle).toHaveAttribute("aria-pressed", "false");
  await expect(page.locator(".boxes .box[data-closed]")).toHaveCount(0);
  // As with the keyboard: focusing brings it into view.
  await toggle.evaluate((button) => (button as HTMLElement).focus());
  await page.keyboard.press("Shift");
  await toggle.dispatchEvent("click");
  await expect(toggle).toHaveAttribute("aria-pressed", "true");
  // Closed ones are listed outside the graph, newest first, and stay closed.
  await expect(page.locator(".boxes .box[data-closed]")).toHaveCount(2);
  await expect(page.getByRole("button", { name: "Restore AC-LOAN-2" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Restore AC-LOAN-1" })).toBeVisible();
  await expect(symbol(page, "AC-LOAN-1")).toHaveCount(0);
  await expect(symbol(page, "AC-LOAN-2")).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Restore closed (2)" })).toBeVisible();
  // One comes back alone, without opening it or changing the current card.
  await page.getByRole("button", { name: "Restore AC-LOAN-2" }).click();
  await expect(page).toHaveURL(/#\/n\/FR-07$/);
  await expect(page.locator(".box.current")).toHaveAttribute("data-key", "n:FR-07");
  await expect(card(page, "AC-LOAN-2")).toHaveCount(0);
  const restored = page.locator('.boxes .box[data-key="n:FR-07/n:AC-LOAN-2"]');
  await expect(restored).toBeVisible();
  expect(await restored.getAttribute("data-closed")).toBeNull();
  await expect(symbol(page, "AC-LOAN-2")).toBeVisible();
  await expect(symbol(page, "AC-LOAN-1")).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Restore closed (1)" })).toBeVisible();
  await expect(page.locator(".boxes .box[data-closed]")).toHaveCount(1);
  await expect(page.getByRole("button", { name: "Restore AC-LOAN-1" })).toBeVisible();
  // Hiding the list leaves the closed box closed.
  await page.getByRole("button", { name: "Show closed (1)" }).dispatchEvent("click");
  await expect(page.locator(".boxes .box[data-closed]")).toHaveCount(0);
  await expect(symbol(page, "AC-LOAN-1")).toHaveCount(0);
});

test("every node has one place, and any link or box leads to it", async ({ page, library }) => {
  await page.goto(await library.view());
  await at(page, FR).locator(".face").click();
  await at(page, AC).locator(".face").click();
  await at(page, `${AC}/n:AC-LOAN-1`).locator(".face").click();
  const child = card(page, "AC-LOAN-1");
  // Up to the container: it opens in its own place, not under its child.
  await child.getByRole("group", { name: "Links" }).getByRole("link", { name: "FR-07", exact: true }).click();
  await expect(page.locator(".box.current")).toHaveAttribute("data-key", "t:library::fr/n:FR-07");
  // Among its children, the open one is marked and leads back to its card.
  const twin = page.locator('.box.elsewhere[data-key="t:library::fr/n:FR-07/n:AC-LOAN-1"]');
  await twin.locator(".face").click();
  await expect(page.locator(".box.current")).toHaveAttribute("data-key", "t:library::fr/t:_std::docs::ac/n:AC-LOAN-1");
  await expect(child).toBeInViewport({ ratio: 0.5 });
  // Also when it is already the current one and out of sight.
  await page.locator(".boxes .svelte-flow__controls-zoomin").click();
  await page.locator(".boxes .svelte-flow__controls-zoomin").click();
  await page.waitForTimeout(300);
  await twin.locator(".face").dispatchEvent("click");
  await expect(child.locator(".bar")).toBeInViewport({ ratio: 0.9 });
});

test("a card opens its element in Traceability and in Table", async ({ page, library }) => {
  await page.goto(await library.view());
  await at(page, FR).locator(".face").click();
  const typeCard = page.locator('[data-testid=node-card][data-id="t:library::fr"]');
  await expect(typeCard.getByRole("link", { name: "Open in Explore" })).toHaveCount(0);
  await typeCard.getByRole("link", { name: "Open in Traceability" }).click();
  await expect(page).toHaveURL(/#\/view\/trace\?from=t%3Alibrary%3A%3Afr/);
  await expect(at(page, "t:library::fr")).toBeVisible();

  // From Traceability, the card points to the other views.
  await at(page, "t:library::fr").locator(".face").click();
  await expect(typeCard.getByRole("link", { name: "Open in Traceability" })).toHaveCount(0);
  await expect(typeCard.getByRole("link", { name: "Open in Explore" })).toBeVisible();
  await expect(typeCard.getByRole("link", { name: "Open in Table" })).toBeVisible();

  await go(page, "#/n/FR-07");
  const nodeCard = page.locator('[data-testid=node-card][data-id="FR-07"]');
  await nodeCard.getByRole("link", { name: "Open in Table" }).click();
  await expect(page).toHaveURL(/#\/view\/table\?open=FR-07/);
  // From Table, also the other views, without pointing to itself.
  await expect(nodeCard.getByRole("link", { name: "Open in Table" })).toHaveCount(0);
  await expect(nodeCard.getByRole("link", { name: "Open in Explore" })).toBeVisible();
  await expect(nodeCard.getByRole("link", { name: "Open in Traceability" })).toBeVisible();
  await nodeCard.getByRole("link", { name: "Open in Traceability" }).click();
  await expect(page).toHaveURL(/#\/view\/trace\?from=FR-07/);
  await at(page, "n:FR-07").locator(".face").click();
  await expect(nodeCard.getByRole("link", { name: "Open in Traceability" })).toHaveCount(0);
  await expect(nodeCard.getByRole("link", { name: "Open in Table" })).toBeVisible();
  await nodeCard.getByRole("link", { name: "Open in Explore" }).click();
  await expect(page).toHaveURL(/#\/n\/FR-07/);
  await expect(nodeCard).toBeVisible();
});

test("show more continues the list from its last item", async ({ page, library }) => {
  library.apply(
    Array.from({ length: 45 }, (_, index) => ({
      op: "create",
      type: "_std::docs::ac",
      id: `AC-LOAN-${index + 10}`,
      parent: "FR-07",
      fields: { statement: { kind: "prose", value: `Given ${index}, then more.` } },
    })),
  );
  await page.goto(await library.view());
  await go(page, "#/n/FR-07");
  const boxes = page.locator('.box[data-key^="n:FR-07/n:"]');
  await expect(boxes).toHaveCount(20);
  for (const count of [40, 47]) {
    const last = boxes.last();
    const key = await last.getAttribute("data-key");
    const more = page.locator(".boxes").getByRole("button", { name: /^Show more/ });
    // As with the keyboard: focusing brings it into view.
    await page.getByRole("button", { name: "Close FR-07", exact: true }).focus();
    await more.evaluate((button) => (button as HTMLElement).focus());
    await page.keyboard.press("Shift");
    await more.dispatchEvent("click");
    await expect(boxes).toHaveCount(count);
    await page.waitForTimeout(900);
    const pane = await page.locator(".boxes").boundingBox();
    const place = await at(page, key ?? "").boundingBox();
    if (!pane || !place) throw new Error("nothing to compare");
    expect(Math.abs(place.y - pane.y - 12)).toBeLessThan(4);
  }
  // Folding something else does not move the view either.
  const before = await page.locator(".boxes .svelte-flow__viewport").getAttribute("style");
  await page.getByRole("button", { name: "Close AC-LOAN-54" }).dispatchEvent("click");
  await page.waitForTimeout(700);
  expect(await page.locator(".boxes .svelte-flow__viewport").getAttribute("style")).toBe(before);
});

test("types, nodes and folders can be shown apart, and all open alike", async ({ page, library }) => {
  await page.goto(await library.view());
  const kinds = async () =>
    new Set(
      await page
        .locator(".boxes .box")
        .evaluateAll((all) => all.map((box) => (box as HTMLElement).dataset["key"]?.[0])),
    );
  await expect.poll(kinds).toEqual(new Set(["t", "f"]));
  await layer(page, "Types").click();
  await expect.poll(kinds).toEqual(new Set(["f"]));
  // Folders start closed and open one by one, down to the files.
  const lending = "f:processes/f:processes%2Flending";
  const file = `${lending}/f:processes%2Flending%2FBOOK-LOAN.dall`;
  await expect(at(page, lending)).toHaveCount(0);
  await at(page, "f:processes").locator(".face").click();
  await expect(at(page, file)).toHaveCount(0);
  await at(page, lending).locator(".face").click();
  await expect(at(page, file)).toContainText("BOOK-LOAN.dall");
  await expect(card(page, "f:processes%2Flending")).toContainText("8 nodes");
  // A file opens what it defines: nodes, or types.
  await at(page, file).locator(".face").click();
  await expect(at(page, `${file}/n:BOOK-LOAN`)).toBeVisible();
  await at(page, "f:types").locator(".face").dispatchEvent("click");
  await at(page, "f:types/f:types%2Flibrary.dall").locator(".face").dispatchEvent("click");
  await expect(card(page, "f:types%2Flibrary.dall")).toContainText("Types defined here");
  await expect(page).toHaveURL(/#\/n\/f%3A/);
  await layer(page, "Folders").click();
  await expect.poll(kinds).toEqual(new Set(["n"]));
  await expect(at(page, "n:FR-07")).toBeVisible();
  // The last one stays, and the ones that return find everything as it was.
  await layer(page, "Nodes").click();
  await expect.poll(kinds).toEqual(new Set(["n"]));
  await layer(page, "Folders").click();
  await expect(card(page, "f:processes%2Flending")).toBeVisible();
});

test("opens file roots in source order even when they have logical parents", async ({ page, library }) => {
  const type = "library::entry";
  const path = "processes/entries.dall";
  library.write("types/entries.dall", `_type ${type} {\n  child: ${type}\n}\n`);
  library.apply([
    { op: "create", type, id: "INDEX", file: "processes/index.dall" },
    { op: "create", type, id: "DETAIL", file: path },
    { op: "create", type, id: "PAGE", file: path },
    { op: "create", type, id: "EMBEDDED", parent: "PAGE" },
    { op: "create", type, id: "REMOTE", file: "processes/remote.dall" },
    { op: "move", id: "PAGE", parent: "INDEX", external: true },
    { op: "move", id: "REMOTE", parent: "PAGE", external: true },
    { op: "move", id: "DETAIL", parent: "PAGE", external: true },
  ]);

  const file = `f:${encodeURIComponent(path)}`;
  await page.goto(`${await library.view()}#/n/${encodeURIComponent(file)}`);
  const fileEntries = card(page, file)
    .locator(".relation-group")
    .filter({
      has: page.getByRole("heading", { name: "Nodes defined here" }),
    })
    .getByRole("link");
  await expect(fileEntries).toHaveText(["DETAIL", "PAGE"]);
  await expect(at(page, `f:processes/${file}/n:DETAIL`)).toBeVisible();
  await expect(at(page, `f:processes/${file}/n:PAGE`)).toBeVisible();

  await fileEntries.filter({ hasText: "PAGE" }).click();
  const children = card(page, "PAGE")
    .locator(".relation-group")
    .filter({
      has: page.getByRole("heading", { name: "contains", exact: true }),
    })
    .getByRole("link");
  await expect(children).toHaveText(["EMBEDDED", "REMOTE", "DETAIL"]);
});

test("shows composed types by their own names in file links, boxes, and the graph", async ({ page, library }) => {
  library.write(
    "types/process.dall",
    `
_type library::process::base {}
_type library::process::commented + library::process::base {}
_type library::activity + library::process::commented {}
_type library::boundary + library::process::commented {}
`,
  );
  const file = "f:types%2Fprocess.dall";
  await page.goto(`${await library.view()}#/n/${encodeURIComponent(file)}`);
  const links = card(page, file).getByRole("group", { name: "Links" });
  await expect(links.getByRole("heading", { name: "Types defined here" })).toBeVisible();

  for (const kind of ["process::base", "process::commented", "activity", "boundary"]) {
    const id = `t:library::${kind}`;
    const name = kind.split("::").at(-1) ?? kind;
    await expect(links.getByRole("link", { name, exact: true })).toHaveCount(1);
    await expect(at(page, `f:types/${file}/${id}`).locator(".face strong")).toHaveText(name);
    await expect(symbol(page, id)).toHaveText(`${name} (0)`);
  }
});

test("a filter leaves what it asks for in the first column", async ({ page, library }) => {
  library.apply([{ op: "flag", id: "AC-LOAN-2", flag: "suspicious" }]);
  await page.goto(await library.view());
  await at(page, FR).locator(".face").click();
  await expect(card(page, FR)).toBeVisible();
  await page.getByRole("button", { name: "Needs attention" }).click();
  await page.getByRole("option", { name: /flagged/ }).click();
  // The flagged node, its type, its file and its parent.
  await expect(page.locator(".boxes .box")).toHaveCount(4);
  await expect(at(page, "n:AC-LOAN-2")).toBeInViewport({ ratio: 1 });
  await expect(at(page, "n:FR-07")).toBeVisible();
  await expect(at(page, "t:_std::docs::ac")).toBeVisible();
  await expect(page.locator(".graph li")).toHaveCount(4);
  await page.keyboard.press("Escape");
  await at(page, "n:AC-LOAN-2").locator(".face").click();
  await expect(card(page, "AC-LOAN-2")).toBeVisible();
  // Without the filter, what was open is back.
  await page.getByRole("button", { name: "Clear", exact: true }).click();
  await expect(card(page, FR)).toBeVisible();

  // Also when Explore opens directly on a card, filtering sets it aside.
  await go(page, "#/view/table");
  await go(page, "#/n/FR-07");
  await expect(card(page, "FR-07")).toBeVisible();
  await page.getByRole("searchbox", { name: "Filter" }).fill("AC-LOAN");
  // Both children, their type, their file and their parent, one hop from the
  // matches; the open FR-07 lists the children below it.
  await expect(page.locator(".boxes .box")).toHaveCount(7);
  await expect(page.locator(".graph li")).toHaveCount(5);
  await expect(symbol(page, "AC-LOAN-1")).toBeVisible();
  await expect(symbol(page, "t:_std::docs::ac")).toBeVisible();
  await expect(symbol(page, "FR-07")).toBeVisible();
  await expect(symbol(page, "BOOK-LOAN")).toHaveCount(0);
});

test("the history leads back to what was opened, most recent first", async ({ page, library }) => {
  await page.goto(await library.view());
  await expect(at(page, FR)).toBeVisible();
  // Nothing was opened: there is nothing to go back to.
  await expect(visits(page)).toHaveCount(0);
  await at(page, FR).locator(".face").click();
  await go(page, "#/n/FR-07");
  await go(page, "#/n/ADR-CARD-2");
  await expect(visits(page)).toHaveText(["ADR-CARD-2", "FR-07", "Functional requirement"]);
  await expect(page.getByRole("navigation", { name: "History" }).getByRole("img", { name: "History" })).toHaveAttribute(
    "title",
    "History",
  );
  // All are seen in full, however long ago they were opened.
  await page.mouse.move(5, 5);
  for (const visit of await visits(page).all()) await expect(visit).toHaveCSS("opacity", "1");

  // The symbol is part of the link, and going back moves it to the front.
  await visits(page).nth(1).locator(".kind").click({ force: true });
  await expect(page).toHaveURL(/#\/n\/FR-07$/);
  await expect(page.locator(".box.current")).toHaveAttribute("data-key", /n:FR-07$/);
  await expect(visits(page)).toHaveText(["FR-07", "ADR-CARD-2", "Functional requirement"]);

  // What is in a hidden layer is still a way back, which shows it again.
  await layer(page, "Types").click();
  await expect(at(page, FR)).toHaveCount(0);
  await visits(page).nth(2).getByRole("link").click();
  await expect(card(page, FR)).toBeVisible();
  await visits(page).nth(1).getByRole("link").click();
  await expect(visits(page)).toHaveText(["FR-07", "Functional requirement", "ADR-CARD-2"]);
  // What is closed stays in the history, and pressing it there shows it again.
  await page.locator(".box.current").getByRole("button", { name: "Close FR-07" }).click();
  await expect(visits(page)).toHaveText(["FR-07", "Functional requirement", "ADR-CARD-2"]);
  await expect(card(page, "FR-07")).toHaveCount(0);
  await visits(page).nth(0).getByRole("link").click();
  await expect(card(page, "FR-07")).toBeVisible();
  await expect(page.locator(".box.current")).toHaveAttribute("data-key", /n:FR-07$/);
  await expect(visits(page)).toHaveText(["FR-07", "Functional requirement", "ADR-CARD-2"]);
  await page.getByRole("button", { name: "Start over" }).click();
  await expect(visits(page)).toHaveCount(0);
});

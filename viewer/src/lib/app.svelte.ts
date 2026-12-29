// Composition root: gives the features their adapters and coordinates what
// involves more than one of them. Each one keeps its own state.

import { Editor } from "./editing/editor.svelte";
import { Arrangement } from "./exploration/arrangement.svelte";
import type { BoxKey } from "./exploration/explorer";
import { Opened, Tracing, Visited } from "./exploration/opened.svelte";
import { Navigator } from "./navigation/navigator.svelte";
import { isDefaultAddress, nodeHref, viewHref, viewOf, type Route, type ViewName } from "./navigation/router";
import { filterParams } from "./search/filters";
import { changeWriter, fetchModel, fetchSession } from "./server/api";
import { embeddedExport, takeToken } from "./server/page";
import { LiveSession } from "./session/live.svelte";
import { renames, type Model } from "./session/model";
import { Source } from "./session/source.svelte";

export type { Model };

const MAX_RECENT = 8;

class App {
  readonly navigator = new Navigator();
  readonly source = new Source();
  readonly live = new LiveSession(
    {
      onpublish: (model, previous) => this.adopt(model, previous),
      onread: () => (this.editor.unread = false),
    },
    fetchModel,
  );
  readonly editor = new Editor(this.live, () => this.source.token, changeWriter);
  /** Shared by the workspaces: going to another one does not lose the way back. */
  readonly visited = new Visited();
  readonly explorer = new Opened(this.visited);
  readonly tracer = new Tracing(this.visited);
  readonly table = new Arrangement();

  paletteOpen = $state(false);
  recent = $state.raw<string[]>([]);
  /** Field shown over the cards. Going anywhere closes it. */
  reading = $state.raw<{ id: string; field: string } | null>(null);
  /** Card holding the link just followed: the next node hangs from it. */
  private origin: string | null = null;

  get model(): Model | null {
    return this.live.model;
  }

  /** Document where reading begins, when configured and present in the model. */
  get startDocument(): string | null {
    const model = this.model;
    const id = model?.profile.start;
    return id && model?.world.elements.has(id) ? id : null;
  }

  async start(): Promise<void> {
    const embedded = embeddedExport();
    if (embedded) {
      this.openExport(embedded.text, embedded.assetUrls);
      return;
    }
    this.source.token = takeToken();
    this.syncRoute();
    try {
      this.source.editable = (await fetchSession()).edit;
    } catch {
      // The model request below reports the connection problem.
    }
    await this.live.start();
  }

  /** Show a static export: embedded in the page or dropped on it. */
  openExport(text: string, assetUrls: Record<string, string> = {}): void {
    this.source.useFile(assetUrls);
    this.editor.reset();
    this.live.open(text);
  }

  /** Keep the route, the filters and what is open over another model. */
  private adopt(model: Model, previous: Model | null): void {
    const { world } = model;
    const names = previous ? renames(previous, model) : new Map<string, string>();
    const back = this.editor.update(model);
    this.visited.adopt(world, names);
    this.explorer.adopt(world, names);
    this.tracer.adopt(world, names);
    this.table.adopt(world, names);
    this.recent = this.recent.map((id) => names.get(id) ?? id);
    if (this.reading) this.reading = { ...this.reading, id: names.get(this.reading.id) ?? this.reading.id };
    this.navigator.rename(names);
    const { route } = this.navigator;
    if (route.name === "node") {
      // Open it when it was not there before; otherwise leave it as it is,
      // which may be folded or out of sight.
      const known = previous?.world.elements.has(route.id) || [...names.values()].includes(route.id);
      if (!known) this.openNode(route.id);
    } else if (previous === null && isDefaultAddress(location.hash)) {
      // A project can name the document where reading starts; a deep link wins.
      const start = this.startDocument;
      if (start) {
        this.navigator.replace(nodeHref(start));
        this.openNode(start);
      }
    }
    // A draft shows on the card of its node.
    for (const id of back) if (world.elements.has(id)) this.explorer.visit(world, id);
    document.title = `${model.manifest.project} · documentall`;
  }

  /** The address changed: a link, the back button or somebody typing. */
  syncRoute(): void {
    const previous = this.navigator.sync();
    this.keepFilters(previous);
    const { route } = this.navigator;
    this.reading = null;
    if (route.name !== "node") {
      this.origin = null;
      return;
    }
    const { id } = route;
    this.openNode(id);
    this.recent = [id, ...this.recent.filter((other) => other !== id)].slice(0, MAX_RECENT);
  }

  /** Filters belong to what is being looked at, not to one view or node. */
  private keepFilters(previous: Route): void {
    const { route } = this.navigator;
    // The address of the same view without them is how they are cleared.
    if (route.name !== "node" && viewOf(route) === viewOf(previous)) return;
    const kept = filterParams(previous.params);
    if (Object.keys(kept).length > 0 && Object.keys(filterParams(route.params)).length === 0)
      this.navigator.setParams(kept);
  }

  /** Open an element, from the box at `key` when one was pressed. */
  openNode(id: string, key?: BoxKey): void {
    const world = this.model?.world;
    if (!world?.elements.has(id)) return;
    this.explorer.visit(world, id, { key, from: this.origin });
    this.origin = null;
    const { route } = this.navigator;
    if (route.name !== "node" || route.id !== id) this.navigator.go(nodeHref(id));
  }

  /** Address of a view, carrying what is open in Explore when it goes to Traceability. */
  viewLink(view: ViewName): string {
    const { route } = this.navigator;
    const from =
      view === "trace" && viewOf(route) === "explore"
        ? route.name === "node"
          ? route.id
          : this.explorer.state.history.find((id) => this.explorer.state.places.has(id))
        : undefined;
    return viewHref(view, from && this.model?.world.elements.has(from) ? { from } : undefined);
  }

  /** Where links lead: to another place of the same view. */
  href(id: string): string {
    const { route } = this.navigator;
    if (route.name !== "view" || route.view === "explore") return nodeHref(id);
    const params = new URLSearchParams(route.params);
    if (route.view !== "trace") {
      params.set("open", id);
      return viewHref(route.view, params);
    }
    // Out of reach, the trace continues from there.
    params.delete("to");
    params.set(this.tracer.reached.has(id) ? "to" : "from", id);
    return viewHref("trace", params);
  }

  /** A link in the card `from` was pressed. */
  follow(id: string, from: string | null): void {
    this.origin = from;
    // The address does not change, so nothing else would bring it into view.
    if (location.hash !== this.href(id)) return;
    this.reading = null;
    const { route } = this.navigator;
    if (route.name === "node") this.openNode(id);
    else if (route.view === "trace" && this.model) this.tracer.visit(this.model.world, id);
  }

  /** Hide a node from the boxes and the graph, keeping it in the history. */
  closeNode(id: string): void {
    this.explorer.close(id);
    const { route } = this.navigator;
    if (route.name !== "node" || route.id !== id) return;
    const previous = this.explorer.state.history.find((other) => this.explorer.state.places.has(other));
    this.navigator.replace(previous ? nodeHref(previous, route.params) : viewHref("explore", route.params));
  }

  restart(): void {
    this.explorer.restart();
    const start = this.startDocument;
    if (start) {
      this.navigator.replace(nodeHref(start));
      this.openNode(start);
    } else {
      this.navigator.go(viewHref("explore"));
    }
  }
}

export const app = new App();

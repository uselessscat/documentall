import { fetchSession } from "./api";
import { Editor } from "./editing/editor.svelte";
import { close, EMPTY, prune, rename, visit, type BoxKey, type Exploration } from "./explorer";
import { nodeHref, parseHash, viewHref, type Route } from "./router";
import { LiveSession } from "./session/live.svelte";
import { renames, type Model } from "./session/model";

export type { Model };

const TOKEN_KEY = "dall-token";
const MAX_RECENT = 8;
/** A trace starts with nodes only: structure is asked for. */
const TRACER: Exploration = { ...EMPTY, layers: new Set(["nodes"]) };

class App {
  readonly live = new LiveSession({
    onpublish: (model, previous) => this.adopt(model, previous),
    onread: () => (this.editor.unread = false),
  });
  readonly editor = new Editor(this.live, () => this.token);
  route = $state.raw<Route>(parseHash(location.hash));
  /** `server` reads and may write through dall; `file` is a static export. */
  source = $state<"server" | "file">("server");
  /** The server was started with `--edit`. */
  editable = $state(false);
  token = $state<string | null>(null);
  assetUrls = $state.raw<Record<string, string>>({});
  paletteOpen = $state(false);
  recent = $state.raw<string[]>([]);
  hover = $state.raw<{ id: string; rect: DOMRect } | null>(null);
  explorer = $state.raw<Exploration>(EMPTY);
  /** The same for the traceability view, whose boxes come from the trace. */
  tracer = $state.raw<Exploration>(TRACER);
  /** What the trace on screen reaches, to follow links inside it. */
  traced = $state.raw<ReadonlySet<string>>(new Set());
  /** Start of the trace that `tracer` belongs to. */
  tracedFrom: string | null = null;
  /** Card holding the link just followed: the next node hangs from it. */
  origin: string | null = null;

  canEdit = $derived(this.source === "server" && this.editable && this.token !== null);

  get model(): Model | null {
    return this.live.model;
  }

  async start(): Promise<void> {
    const embedded = document.getElementById("dall-export")?.textContent;
    if (embedded) {
      this.assetUrls = JSON.parse(document.getElementById("dall-assets")?.textContent ?? "{}");
      this.openText(embedded);
      return;
    }
    this.takeToken();
    try {
      this.editable = (await fetchSession()).edit;
    } catch {
      // The model request below reports the connection problem.
    }
    await this.live.start();
  }

  /** The token arrives once in the fragment; keep it for this tab only. */
  private takeToken(): void {
    const token = /^#token=([0-9a-f]+)$/.exec(location.hash)?.[1];
    if (token) {
      sessionStorage.setItem(TOKEN_KEY, token);
      history.replaceState(null, "", "#/");
    }
    this.token = sessionStorage.getItem(TOKEN_KEY);
    this.syncRoute();
  }

  /** Show a static export: embedded in the page or dropped on it. */
  openText(text: string): void {
    this.source = "file";
    this.editor.reset();
    this.live.open(text);
  }

  /** Keep the route, the filters and what is open over another model. */
  private adopt(model: Model, previous: Model | null): void {
    const { elements } = model.world;
    const names = previous ? renames(previous, model) : new Map<string, string>();
    const back = this.editor.update(model);
    this.explorer = prune(rename(this.explorer, names), model.world);
    this.tracer = prune(rename(this.tracer, names), model.world);
    this.recent = this.recent.map((id) => names.get(id) ?? id);
    if (this.tracedFrom) this.tracedFrom = names.get(this.tracedFrom) ?? this.tracedFrom;
    this.followNames(names);
    if (this.route.name === "node") {
      // Open it when it was not there before; otherwise leave it as it is,
      // which may be folded or out of sight.
      const { id } = this.route;
      const known = previous?.world.elements.has(id) || [...names.values()].includes(id);
      if (!known) this.openNode(id);
    }
    // A draft shows on the card of its node.
    for (const id of back) if (elements.has(id)) this.explorer = visit(this.explorer, model.world, id);
    document.title = `${model.manifest.project} · documentall`;
  }

  /** The address names nodes too. */
  private followNames(names: ReadonlyMap<string, string>): void {
    const { route } = this;
    if (route.name === "node") {
      const name = names.get(route.id);
      if (name) this.replaceHash(nodeHref(name, route.params));
      return;
    }
    const params = new URLSearchParams(route.params);
    for (const key of ["from", "to"]) {
      const name = names.get(params.get(key) ?? "");
      if (name) params.set(key, name);
    }
    if (params.toString() !== route.params.toString()) this.replaceHash(viewHref(route.view, params));
  }

  syncRoute(): void {
    const previous = this.route;
    this.route = parseHash(location.hash);
    this.hover = null;
    if (this.route.name === "node") {
      // Filters belong to the exploration, not to one of its nodes.
      const exploring = previous.name === "node" || previous.view === "explore";
      if (exploring && previous.params.size > 0 && this.route.params.size === 0) {
        this.replaceHash(nodeHref(this.route.id, previous.params));
      }
      this.openNode(this.route.id);
      const { id } = this.route;
      this.recent = [id, ...this.recent.filter((other) => other !== id)].slice(0, MAX_RECENT);
    }
  }

  /** Open an element, from the box at `key` when one was pressed. */
  openNode(id: string, key?: BoxKey): void {
    const world = this.model?.world;
    if (!world?.elements.has(id)) return;
    this.explorer = visit(this.explorer, world, id, { key, from: this.origin });
    this.origin = null;
    if (this.route.name !== "node" || this.route.id !== id) location.hash = nodeHref(id);
  }

  /** Where links lead: to another place of the same view. */
  href(id: string): string {
    if (this.route.name !== "view" || this.route.view !== "trace") return nodeHref(id);
    const params = new URLSearchParams(this.route.params);
    // Out of reach, the trace continues from there.
    params.delete("to");
    params.set(this.traced.has(id) ? "to" : "from", id);
    return viewHref("trace", params);
  }

  /** A link in the card `from` was pressed. */
  follow(id: string, from: string | null): void {
    this.origin = from;
    // The address does not change, so nothing else would bring it into view.
    if (location.hash !== this.href(id)) return;
    if (this.route.name === "node") this.openNode(id);
    else if (this.model) this.tracer = visit(this.tracer, this.model.world, id);
  }

  /** Remove a node from the boxes and the graph. */
  closeNode(id: string): void {
    this.explorer = close(this.explorer, id);
    if (this.route.name !== "node" || this.route.id !== id) return;
    const [previous] = this.explorer.history;
    const params = this.route.params;
    this.replaceHash(previous ? nodeHref(previous, params) : viewHref("explore", params));
  }

  restart(): void {
    this.explorer = { ...EMPTY, layers: this.explorer.layers };
    location.hash = viewHref("explore");
  }

  private replaceHash(hash: string): void {
    history.replaceState(null, "", hash);
    this.route = parseHash(hash);
  }

  /** Update query parameters of the current view without adding history. */
  setParams(changes: Record<string, string | string[] | null>): void {
    const params = new URLSearchParams(this.route.params);
    for (const [key, value] of Object.entries(changes)) {
      params.delete(key);
      for (const item of Array.isArray(value) ? value : [value]) {
        if (item) params.append(key, item);
      }
    }
    const path = location.hash.split("?")[0] || "#/view/explore";
    const query = params.toString();
    this.replaceHash(query ? `${path}?${query}` : path);
  }
}

export const app = new App();

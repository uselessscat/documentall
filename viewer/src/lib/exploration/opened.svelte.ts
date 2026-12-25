import { layerOf } from "../model/ids";
import type { World } from "../model/world";
import { close, EMPTY, prune, rename, visit, type BoxKey, type Exploration } from "./explorer";

/** What was opened in any of the workspaces, most recent first: the way back. */
export class Visited {
  ids = $state.raw<readonly string[]>([]);

  add(id: string): void {
    this.ids = [id, ...this.ids.filter((other) => other !== id)];
  }

  remove(ids: readonly string[]): void {
    this.ids = this.ids.filter((id) => !ids.includes(id));
  }

  /** Follow the elements to another version of the model. */
  adopt(world: World, names: ReadonlyMap<string, string>): void {
    this.ids = this.ids.map((id) => names.get(id) ?? id).filter((id) => world.elements.has(id));
  }
}

/** What is open in a workspace, kept while other views are on screen. */
export class Opened {
  state = $state.raw<Exploration>(EMPTY);

  constructor(protected readonly visited: Visited) {}

  visit(world: World, id: string, at?: { key?: BoxKey | undefined; from?: string | null }): void {
    this.state = visit(this.state, world, id, at);
    this.visited.add(id);
  }

  close(id: string): void {
    this.state = close(this.state, id);
    this.visited.remove([id]);
  }

  /** Close everything; the layers stay as they were chosen. */
  restart(): void {
    this.visited.remove(this.state.history);
    this.state = { ...EMPTY, layers: this.state.layers };
  }

  /** Follow the nodes to another version of the model. */
  adopt(world: World, names: ReadonlyMap<string, string>): void {
    this.state = prune(rename(this.state, names), world);
  }
}

/** The same for a trace, whose boxes come from what it reaches. */
export class Tracing extends Opened {
  /** What the trace on screen reaches, to follow links inside it. */
  reached = $state.raw<ReadonlySet<string>>(new Set());
  /** Start of the trace that the state belongs to. */
  private from: string | null = null;

  constructor(visited: Visited) {
    super(visited);
    // A trace starts with nodes only: structure is asked for.
    this.state = { ...EMPTY, layers: new Set(["nodes"]) };
  }

  /**
   * Another start is another trace, and its layer has to be visible. A start
   * that was `chosen`, not the default one, counts as visited.
   */
  begin(world: World, id: string, chosen = false): void {
    if (this.from === id) return;
    this.from = id;
    const known = world.elements.has(id) ? [layerOf(id)] : [];
    this.state = { ...EMPTY, layers: new Set([...this.state.layers, ...known]) };
    if (chosen && known.length > 0) this.visited.add(id);
  }

  override adopt(world: World, names: ReadonlyMap<string, string>): void {
    super.adopt(world, names);
    if (this.from) this.from = names.get(this.from) ?? this.from;
  }
}

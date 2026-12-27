import type { World } from "../model/world";
import { toggle } from "./explorer";

/** How the rows of the table were arranged, kept while other views are on screen. */
export class Arrangement {
  /** Nodes that stay at the top, in the order in which they were put. */
  pinned = $state.raw<readonly string[]>([]);
  /** Rows that show their links, by path: the IDs that lead to each one, with slashes. */
  unfolded = $state.raw<ReadonlySet<string>>(new Set());

  /** A new pin goes after the others. */
  pin(id: string): void {
    this.pinned = this.pinned.includes(id) ? this.pinned.filter((other) => other !== id) : [...this.pinned, id];
  }

  /** Put a pinned node at `place` among the others. */
  move(id: string, place: number): void {
    const others = this.pinned.filter((other) => other !== id);
    if (others.length === this.pinned.length) return;
    const next = others.toSpliced(Math.max(0, place), 0, id);
    if (next.some((other, index) => other !== this.pinned[index])) this.pinned = next;
  }

  fold(path: string): void {
    this.unfolded = toggle(this.unfolded, path);
  }

  restart(): void {
    this.pinned = [];
    this.unfolded = new Set();
  }

  /** Follow the nodes to another version of the model. */
  adopt(world: World, names: ReadonlyMap<string, string>): void {
    const now = (id: string) => names.get(id) ?? id;
    this.pinned = this.pinned.map(now).filter((id) => world.elements.has(id));
    this.unfolded = new Set(
      [...this.unfolded]
        .map((path) => path.split("/").map(now))
        .filter((path) => path.every((id) => world.elements.has(id)))
        .map((path) => path.join("/")),
    );
  }
}

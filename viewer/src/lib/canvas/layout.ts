// The page's side of the layout: it asks for places and hears them as they
// come. Placing is a help, not a condition: without a worker, or while it
// thinks, everything stays where it is and can be moved by hand.

import type { Link } from "./force-layout";
import type { Point } from "./geometry";
import type { Order, Places } from "./layout-run";

/** What is needed of a `Worker`. */
export interface Port {
  postMessage: (order: Order) => void;
  onmessage: ((event: MessageEvent<Places>) => void) | null;
  terminate: () => void;
}

export interface Drawing {
  places: ReadonlyMap<string, Point>;
  links: readonly Link[];
  radii: ReadonlyMap<string, number>;
  fixed: ReadonlySet<string>;
  focus: string | null;
  heat: number;
  live: boolean;
}

export class Layout {
  private run = 0;
  private ids: string[] = [];
  /** Their names when it started. */
  private given: string[] = [];
  /** Whether places are still coming. */
  running = false;

  constructor(
    private readonly port: Port | null,
    onplaces: (places: Map<string, Point>, done: boolean) => void,
  ) {
    if (!port) return;
    port.onmessage = ({ data: { run, places, done } }) => {
      if (run !== this.run || !this.running) return;
      this.running = !done;
      onplaces(
        new Map(this.ids.map((id, index) => [id, { x: places[2 * index] ?? 0, y: places[2 * index + 1] ?? 0 }])),
        done,
      );
    };
  }

  start({ places, links, radii, fixed, focus, heat, live }: Drawing): void {
    if (!this.port) return;
    this.run += 1;
    this.running = true;
    this.ids = this.given = [...places.keys()];
    this.port.postMessage({
      type: "start",
      run: this.run,
      ids: this.ids,
      places: [...places.values()],
      links: [...links],
      radii: this.ids.map((id) => radii.get(id) ?? 0),
      fixed: [...fixed],
      focus,
      heat,
      live,
    });
  }
  /** The worker goes on with the names it was given. */
  rename(names: ReadonlyMap<string, string>): void {
    this.ids = this.ids.map((id) => names.get(id) ?? id);
  }
  hold(id: string, at: Point): void {
    this.port?.postMessage({ type: "hold", id: this.given[this.ids.indexOf(id)] ?? id, at });
  }
  release(): void {
    this.port?.postMessage({ type: "release" });
  }
  stop(): void {
    if (this.running) this.port?.postMessage({ type: "stop" });
    this.running = false;
  }
  end(): void {
    this.port?.terminate();
  }
}

import { parseHash, renamedHref, type Route } from "./router";

/** The address on screen, as state. */
export class Navigator {
  route = $state.raw<Route>(parseHash(location.hash));

  /** Read the address again. Returns the route it replaces. */
  sync(): Route {
    const previous = this.route;
    this.route = parseHash(location.hash);
    return previous;
  }

  /** Go to an address, adding it to the history. */
  go(hash: string): void {
    location.hash = hash;
  }

  /** Change the address without adding history. */
  replace(hash: string): void {
    history.replaceState(null, "", hash);
    this.route = parseHash(hash);
  }

  /** The address names nodes too. */
  rename(names: ReadonlyMap<string, string>): void {
    const address = renamedHref(this.route, names);
    if (address) this.replace(address);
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
    this.replace(query ? `${path}?${query}` : path);
  }
}

export const VIEWS = ["explore", "table", "trace", "matrix", "checks"] as const;

export type ViewName = (typeof VIEWS)[number];

export type Route =
  | { name: "node"; id: string; params: URLSearchParams }
  | { name: "view"; view: ViewName; params: URLSearchParams };

/** `#/n/<ID>?...` and `#/view/<name>?...`; anything else is the default view. */
export function parseHash(hash: string): Route {
  const [path = "", query = ""] = hash.replace(/^#/, "").split("?", 2);
  const params = new URLSearchParams(query);
  const [, section, rest = ""] = path.split("/");
  if (section === "n" && rest) {
    try {
      return { name: "node", id: decodeURIComponent(rest), params };
    } catch {
      // Malformed escape: fall through to the default view.
    }
  }
  if (section === "view" && (VIEWS as readonly string[]).includes(rest)) {
    return { name: "view", view: rest as ViewName, params };
  }
  return { name: "view", view: "explore", params: new URLSearchParams() };
}

/** The view that shows `route`: nodes are read in Explore. */
export const viewOf = (route: Route): ViewName => (route.name === "node" ? "explore" : route.view);

type Params = URLSearchParams | Record<string, string | string[] | undefined>;

function query(params: Params | undefined): string {
  if (!params) return "";
  let search: URLSearchParams;
  if (params instanceof URLSearchParams) {
    search = params;
  } else {
    search = new URLSearchParams();
    for (const [key, value] of Object.entries(params)) {
      for (const item of Array.isArray(value) ? value : [value]) {
        if (item) search.append(key, item);
      }
    }
  }
  const text = search.toString();
  return text ? `?${text}` : "";
}

/** Whether the address names no destination of its own (the landing page). */
export function isDefaultAddress(hash: string): boolean {
  const [path = "", query = ""] = hash.replace(/^#/, "").split("?", 2);
  return (path === "" || path === "/") && query === "";
}

export function nodeHref(id: string, params?: Params): string {
  return `#/n/${encodeURIComponent(id)}${query(params)}`;
}

export function viewHref(view: ViewName, params?: Params): string {
  return `#/view/${view}${query(params)}`;
}

/** The address of `route` once its nodes have other IDs; `null` when it names none of them. */
export function renamedHref(route: Route, names: ReadonlyMap<string, string>): string | null {
  if (route.name === "node") {
    const name = names.get(route.id);
    return name ? nodeHref(name, route.params) : null;
  }
  const params = new URLSearchParams(route.params);
  for (const key of ["from", "to", "open"]) {
    const name = names.get(params.get(key) ?? "");
    if (name) params.set(key, name);
  }
  return params.toString() === route.params.toString() ? null : viewHref(route.view, params);
}

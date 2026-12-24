export const VIEWS = [
  "cards",
  "list",
  "table",
  "graph",
  "process",
  "trace",
  "matrix",
  "coverage",
  "sources",
  "attention",
] as const;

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
  return { name: "view", view: "cards", params: new URLSearchParams() };
}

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

export function nodeHref(id: string, params?: Params): string {
  return `#/n/${encodeURIComponent(id)}${query(params)}`;
}

export function viewHref(view: ViewName, params?: Params): string {
  return `#/view/${view}${query(params)}`;
}

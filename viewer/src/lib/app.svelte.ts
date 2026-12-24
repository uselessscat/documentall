import { ApiError, fetchExport, fetchSession, submit, type Change } from "./api";
import { attention } from "./attention";
import { parseExport, type Bundle } from "./bundle";
import { edgeTypes, kindStyles } from "./colors";
import { facets } from "./filters";
import { buildGraph } from "./graph";
import { nodeHref, parseHash, type Route } from "./router";
import { createSearch } from "./search";
import type { Diagnostic, Envelope, WriteResult } from "./types";

const TOKEN_KEY = "dall-token";
const MAX_RECENT = 8;

/** Everything derived once per export. */
function derive(bundle: Bundle) {
  return {
    ...bundle,
    search: createSearch(bundle),
    graph: buildGraph(bundle),
    facets: facets(bundle),
    kindStyles: kindStyles(bundle),
    edgeTypes: edgeTypes(bundle),
    attention: attention(bundle),
  };
}

export type Model = ReturnType<typeof derive>;

export interface Failure {
  message: string;
  diagnostics: Diagnostic[];
  conflict: boolean;
}

export interface Proposal {
  title: string;
  change: Change;
  /** Dry-run outcome; both are null while it is being computed. */
  preview: Envelope<WriteResult> | null;
  failure: Failure | null;
  writing: boolean;
  onapplied?: () => void;
}

function failureOf(error: unknown): Failure {
  if (error instanceof ApiError) {
    return { message: error.message, diagnostics: error.diagnostics, conflict: error.conflict };
  }
  return {
    message: error instanceof Error ? error.message : String(error),
    diagnostics: [],
    conflict: false,
  };
}

class App {
  model = $state.raw<Model | null>(null);
  failure = $state.raw<Failure | null>(null);
  loading = $state(true);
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
  proposal = $state.raw<Proposal | null>(null);
  notice = $state<string | null>(null);

  canEdit = $derived(this.source === "server" && this.editable && this.token !== null);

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
      // The export request below reports the connection problem.
    }
    await this.reload();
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
    this.show(() => text);
  }

  async reload(): Promise<void> {
    this.loading = true;
    try {
      const text = await fetchExport();
      this.show(() => text);
    } catch (error) {
      this.show(() => {
        throw error;
      });
    }
  }

  private show(read: () => string): void {
    try {
      const model = derive(parseExport(read()));
      this.model = model;
      this.failure = null;
      document.title = `${model.manifest.project} · documentall`;
    } catch (error) {
      this.failure = failureOf(error);
    }
    this.loading = false;
  }

  syncRoute(): void {
    this.route = parseHash(location.hash);
    this.hover = null;
    if (this.route.name === "node") {
      const { id } = this.route;
      this.recent = [id, ...this.recent.filter((other) => other !== id)].slice(0, MAX_RECENT);
    }
  }

  /** Node IDs stacked beside the main one, from the URL. */
  get side(): string[] {
    return this.route.params.getAll("side");
  }

  openBeside(id: string): void {
    if (this.route.name !== "node") {
      location.hash = nodeHref(id);
      return;
    }
    const side = [id, ...this.side.filter((other) => other !== id)].slice(0, 4);
    location.hash = nodeHref(this.route.id, { side });
  }

  closeBeside(id: string): void {
    if (this.route.name !== "node") return;
    location.hash = nodeHref(this.route.id, { side: this.side.filter((other) => other !== id) });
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
    const path = location.hash.split("?")[0] || "#/view/cards";
    const query = params.toString();
    history.replaceState(null, "", query ? `${path}?${query}` : path);
    this.route = parseHash(location.hash);
  }

  /** Preview a change with a dry run; nothing is written until `confirm`. */
  async propose(title: string, change: Change, onapplied?: () => void): Promise<void> {
    if (!this.model || !this.token) return;
    const proposal: Proposal = {
      title,
      change,
      preview: null,
      failure: null,
      writing: false,
      onapplied,
    };
    this.proposal = proposal;
    const revision = this.model.manifest.revision;
    try {
      const preview = await submit(change, { token: this.token, revision, dryRun: true });
      if (this.proposal === proposal) this.proposal = { ...proposal, preview };
    } catch (error) {
      if (this.proposal === proposal) this.proposal = { ...proposal, failure: failureOf(error) };
    }
  }

  async confirm(): Promise<void> {
    const proposal = this.proposal;
    if (!proposal?.preview || proposal.writing || !this.model || !this.token) return;
    this.proposal = { ...proposal, writing: true };
    const revision = this.model.manifest.revision;
    try {
      const { data } = await submit(proposal.change, { token: this.token, revision, dryRun: false });
      // The dialog stays until the new revision is loaded: acting on the old
      // one in between would be a conflict with ourselves.
      await this.reload();
      this.proposal = null;
      const files = data?.changed_files ?? [];
      this.notice = files.length > 0 ? `Written: ${files.join(", ")}` : "No changes were needed";
      proposal.onapplied?.();
    } catch (error) {
      this.proposal = { ...proposal, preview: null, failure: failureOf(error) };
    }
  }

  /** After a conflict: load the current model and preview the same change. */
  async reloadAndRetry(): Promise<void> {
    const proposal = this.proposal;
    if (!proposal) return;
    await this.reload();
    if (this.failure) this.proposal = null;
    else await this.propose(proposal.title, proposal.change, proposal.onapplied);
  }
}

export const app = new App();

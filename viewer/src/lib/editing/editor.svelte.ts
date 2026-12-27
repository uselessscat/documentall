import type { ModelNode } from "../model/types";
import { failureOf, type Failure } from "../session/failure";
import type { LiveSession } from "../session/live.svelte";
import type { Model } from "../session/model";
import { guarded, type Change, type ChangeWriter, type Envelope, type WriteResult } from "./change";
import { draftOf, reconcile, sameValues, type Draft } from "./draft";

export type Panel = "edit" | "child" | "move" | "rename" | "delete";

/** A node that is being described and does not exist yet. */
export class Creation {
  kind = $state("");
  id = $state("");
  after = $state("");
  file = $state("");
  draft = $state<Draft>({});

  get touched(): boolean {
    return this.id !== "" || Object.values(this.draft).some((values) => values.some(({ value }) => value !== ""));
  }
}

/** A panel open on a node, with what was typed in it. Outlives its card. */
export class NodeForm {
  /** The node as it is now or, once it is gone, as it was. */
  node = $state.raw() as ModelNode;
  /** The node is no longer in the model. */
  lost = $state(false);

  /** `edit`: the values the draft started from, field by field. */
  base = $state.raw<Draft>({});
  draft = $state<Draft>({});
  /** Fields changed here and on disk to different values: what the disk has. */
  conflicts = $state.raw<Draft>({});
  /** `child`. */
  readonly creation = new Creation();
  /** `rename` and `move`: only what was chosen, so the rest follows the node. */
  id = $state<string | null>(null);
  parent = $state<string | null>(null);
  place = $state("end");
  external = $state<boolean | null>(null);

  constructor(
    model: Model,
    node: ModelNode,
    readonly panel: Panel,
  ) {
    this.node = node;
    const type = model.profile.types[node.type];
    if (type) {
      this.base = draftOf(node, type);
      this.draft = structuredClone(this.base);
    }
  }

  get undecided(): boolean {
    return Object.keys(this.conflicts).length > 0;
  }

  get touched(): boolean {
    if (this.panel === "edit") {
      return Object.keys(this.draft).some((field) => !sameValues(this.draft[field], this.base[field]));
    }
    return this.creation.touched || this.id !== null || this.parent !== null || this.external !== null;
  }

  /** Follow the node to another version of the model. */
  update(model: Model, node: ModelNode | undefined): void {
    this.lost = node === undefined;
    if (!node) return;
    this.node = node;
    const type = model.profile.types[node.type];
    if (this.panel !== "edit" || !type) return;
    const merged = reconcile(this.base, $state.snapshot(this.draft), draftOf(node, type));
    this.base = merged.base;
    this.conflicts = merged.conflicts;
    // Only these: replacing the rest would disturb whoever is typing.
    for (const [field, values] of Object.entries(merged.updated)) this.draft[field] = values;
  }

  /** Decide a field that has two values. Either way the disk is its new base. */
  resolve(field: string, keep: "mine" | "theirs"): void {
    const { [field]: theirs, ...others } = this.conflicts;
    if (!theirs) return;
    if (keep === "theirs") this.draft[field] = structuredClone(theirs);
    this.base = { ...this.base, [field]: theirs };
    this.conflicts = others;
  }
}

export interface Request {
  title: string;
  change: Change;
  /** It is on disk: close what it came from. */
  onwritten?: () => void;
  /** Address to go to once the new model is loaded. */
  next?: string;
}

/**
 * Computes the change from the present state of its form, for every attempt.
 * `null` when it cannot be asked for: the form tells why.
 */
export type Build = () => Request | null;

export interface Proposal extends Request {
  build: Build;
  /** Written without a preview. */
  direct: boolean;
  /** Revision the preview was asked for. */
  revision: string;
  /** Dry-run outcome; both are null while it is being computed. */
  preview: Envelope<WriteResult> | null;
  failure: Failure | null;
  writing: boolean;
}

/** Drafts, and the change being previewed and confirmed. */
export class Editor {
  forms = $state.raw<readonly NodeForm[]>([]);
  proposal = $state.raw<Proposal | null>(null);
  notice = $state<string | null>(null);
  /** The last change is on disk, but the model with it could not be loaded. */
  unread = $state(false);

  constructor(
    private readonly live: LiveSession,
    private readonly token: () => string | null,
    private readonly writer: ChangeWriter,
  ) {}

  /** A change is being written without a preview. */
  get saving(): boolean {
    return this.proposal?.direct === true && this.proposal.failure === null;
  }

  /** The model is no longer the one that was previewed. */
  get outdated(): boolean {
    const { proposal } = this;
    if (!proposal?.preview || proposal.failure || proposal.writing) return false;
    return proposal.revision !== this.live.model?.manifest.revision;
  }

  formOf(node: ModelNode): NodeForm | undefined {
    return this.forms.find((form) => !form.lost && form.node.id === node.id);
  }

  /** Open a panel of a node, or close it if it is the open one. */
  toggle(model: Model, node: ModelNode, panel: Panel): void {
    const open = this.formOf(node);
    const others = this.forms.filter((form) => form !== open);
    this.forms = open?.panel === panel ? others : [...others, new NodeForm(model, node, panel)];
  }

  close(form: NodeForm): void {
    this.forms = this.forms.filter((other) => other !== form);
  }

  reset(): void {
    this.forms = [];
    this.proposal = null;
    this.notice = null;
    this.unread = false;
  }

  /** Bring the drafts to a new model. Returns the nodes that were gone and are back. */
  update(model: Model): string[] {
    if (this.forms.length === 0) return [];
    const byNid = new Map(model.nodes.map((node) => [node.nid, node]));
    const back: string[] = [];
    for (const form of this.forms) {
      const wasLost = form.lost;
      // Never by ID: another node may have taken it.
      form.update(model, byNid.get(form.node.nid));
      if (wasLost && !form.lost) back.push(form.node.id);
    }
    // Nothing would be lost with these.
    this.forms = this.forms.filter((form) => !form.lost || form.touched);
    return back;
  }

  dismiss(): void {
    if (!this.proposal?.writing) this.proposal = null;
  }

  /** The change that a form asks for, over the model on screen. */
  private request(build: Build, direct: boolean): Proposal | null {
    const { model } = this.live;
    const request = model && build();
    if (!request) return null;
    const { change } = request;
    return {
      ...request,
      change: change.type === "ops" ? { ...change, ops: guarded(change.ops, model.byId) } : change,
      build,
      direct,
      revision: model.manifest.revision,
      preview: null,
      failure: null,
      writing: direct,
    };
  }

  /** Write a change at once. Only a problem is shown. */
  async save(build: Build): Promise<void> {
    if (this.proposal?.writing) return;
    const token = this.token();
    const writing = token ? this.request(build, true) : null;
    this.proposal = writing;
    if (token && writing) await this.finish(writing, () => this.writer.write(writing.change, token));
  }

  /** Preview a change; nothing is written until `confirm`. */
  async propose(build: Build): Promise<void> {
    if (this.proposal?.writing) return;
    const token = this.token();
    const proposal = token ? this.request(build, false) : null;
    this.proposal = proposal;
    if (!token || !proposal) return;
    const { revision } = proposal;
    try {
      const preview = await this.writer.preview(proposal.change, { token, revision });
      if (this.proposal === proposal) this.proposal = { ...proposal, preview };
    } catch (error) {
      if (this.proposal === proposal) this.proposal = { ...proposal, failure: failureOf(error) };
    }
  }

  /** Load the current model and ask again for what the form says now. */
  async retry(): Promise<void> {
    if (!this.proposal) return;
    const waiting: Proposal = { ...this.proposal, preview: null, failure: null };
    this.proposal = waiting;
    await this.live.reload();
    // Closed meanwhile.
    if (this.proposal !== waiting) return;
    if (this.live.failure) this.proposal = null;
    else if (waiting.direct) await this.save(waiting.build);
    else await this.propose(waiting.build);
  }

  /** Write exactly what was previewed. */
  async confirm(): Promise<void> {
    const { proposal } = this;
    const token = this.token();
    const id = proposal?.preview?.data?.proposal_id;
    if (!proposal || !id || !token || proposal.writing || this.outdated) return;
    const writing: Proposal = { ...proposal, failure: null, writing: true };
    this.proposal = writing;
    await this.finish(writing, () => this.writer.confirm(id, token));
  }

  private async finish(writing: Proposal, write: () => Promise<Envelope<WriteResult>>): Promise<void> {
    // Only opening a static export takes it away: what is written stays
    // written, but nothing here is about that model any more.
    const abandoned = () => this.proposal !== writing;
    let written: WriteResult | null;
    try {
      written = (await write()).data;
    } catch (error) {
      if (abandoned()) return;
      const failure = failureOf(error);
      // Without an answer it may be written or not. The preview stays, because
      // confirming it again never writes twice. Nor is it spent when another
      // program was writing.
      const preview = failure.status === 0 || failure.status === 503 ? writing.preview : null;
      this.proposal = { ...writing, writing: false, preview, failure };
      return;
    }
    if (abandoned()) return;
    writing.onwritten?.();
    // From here on only the reading can fail. The dialog stays until then:
    // acting on the old model would be a conflict with ourselves.
    await this.live.reload();
    if (abandoned()) return;
    this.unread = this.live.failure !== null;
    this.proposal = null;
    const files = written?.changed_files ?? [];
    this.notice = files.length > 0 ? `Written: ${files.join(", ")}` : "No changes were needed";
    if (writing.next) location.hash = writing.next;
  }
}

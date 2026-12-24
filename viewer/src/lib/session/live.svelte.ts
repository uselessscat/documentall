import { failureOf, type Failure } from "./failure";
import { readModel, type Model } from "./model";

const INTERVAL = 2000;

/** Port to where the model is read from; `null` when it is still the one tagged `etag`. */
export type ReadModel = (
  etag: string | null,
  signal?: AbortSignal,
) => Promise<{ text: string; etag: string | null } | null>;

interface Events {
  /** Another model is on screen; `previous` is the one it replaces. */
  onpublish: (model: Model, previous: Model | null) => void;
  /** The server answered, with a new model or because nothing changed. */
  onread?: () => void;
}

/** The published model, kept up to date with the files the server reads. */
export class LiveSession {
  model = $state.raw<Model | null>(null);
  /** Why the last read failed; the last valid model stays published. */
  failure = $state.raw<Failure | null>(null);
  /** A read somebody is waiting for, unlike the periodic ones. */
  loading = $state(true);

  private etag: string | null = null;
  private reading: { answer: Promise<void>; abort: AbortController } | null = null;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private following = false;
  /** A static export took the place of the server, for good. */
  private detached = false;

  constructor(
    private readonly events: Events,
    private readonly read: ReadModel,
  ) {}

  /** Read now and keep reading while the tab is visible. */
  async start(): Promise<void> {
    if (this.detached) return;
    this.following = true;
    document.addEventListener("visibilitychange", this.wake);
    await this.refresh();
  }

  /** Show a static export instead: nothing read from the server matters now. */
  open(text: string): void {
    if (this.following) document.removeEventListener("visibilitychange", this.wake);
    this.following = false;
    this.detached = true;
    clearTimeout(this.timer);
    this.reading?.abort.abort();
    this.reading = null;
    this.etag = null;
    try {
      this.publish(text);
      this.failure = null;
    } catch (error) {
      this.failure = failureOf(error);
    }
    this.loading = false;
  }

  /** Read again, dropping a read that started before what is wanted now. */
  async reload(): Promise<void> {
    if (this.detached) return;
    this.loading = true;
    this.reading?.abort.abort();
    this.reading = null;
    await this.refresh();
  }

  /** Read once; whoever asks meanwhile waits for the same answer. */
  refresh(): Promise<void> {
    if (this.detached) return Promise.resolve();
    if (this.reading) return this.reading.answer;
    clearTimeout(this.timer);
    const abort = new AbortController();
    const answer = this.load(abort.signal);
    this.reading = { answer, abort };
    return answer;
  }

  private async load(signal: AbortSignal): Promise<void> {
    try {
      const answer = await this.read(this.etag, signal);
      if (signal.aborted) return;
      if (answer) {
        this.publish(answer.text);
        // Only now: a model that could not be shown must be asked for again.
        this.etag = answer.etag;
      }
      this.failure = null;
      this.events.onread?.();
    } catch (error) {
      if (signal.aborted) return;
      const failure = failureOf(error);
      // The same problem every two seconds is not news.
      if (JSON.stringify(failure) !== JSON.stringify(this.failure)) this.failure = failure;
    }
    this.reading = null;
    this.loading = false;
    if (this.following && !document.hidden) this.timer = setTimeout(() => void this.refresh(), INTERVAL);
  }

  private publish(text: string): void {
    const previous = this.model;
    const model = readModel(text);
    this.model = model;
    this.events.onpublish(model, previous);
  }

  private readonly wake = (): void => {
    if (document.hidden) clearTimeout(this.timer);
    else void this.refresh();
  };
}

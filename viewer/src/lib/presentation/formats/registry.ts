import type { FormatStrategy } from "./format";

/** Strategies by the name profiles use. New formats are registered, not branched on. */
export class FormatRegistry {
  private readonly strategies = new Map<string, FormatStrategy>();

  /** `initial` reads fields without a format; `fallback`, those with one that is not registered. */
  constructor(
    private readonly initial: FormatStrategy,
    private readonly fallback: FormatStrategy,
  ) {
    this.register(initial);
    this.register(fallback);
  }

  register(strategy: FormatStrategy): void {
    if (this.strategies.has(strategy.id)) throw new Error(`Format '${strategy.id}' is already registered`);
    this.strategies.set(strategy.id, strategy);
  }

  get(id: string | undefined): FormatStrategy {
    return id === undefined ? this.initial : (this.strategies.get(id) ?? this.fallback);
  }

  isInitial(id: string | undefined): boolean {
    return this.get(id) === this.initial;
  }
}

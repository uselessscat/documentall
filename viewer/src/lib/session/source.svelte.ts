/** Where the model comes from, and what that allows. */
export class Source {
  /** `server` reads and may write through dall; `file` is a static export. */
  kind = $state<"server" | "file">("server");
  /** The server was started with `--edit`. */
  editable = $state(false);
  token = $state<string | null>(null);
  /** Locations of the assets a static export carries. */
  assetUrls = $state.raw<Record<string, string>>({});

  canEdit = $derived(this.kind === "server" && this.editable && this.token !== null);

  /** A static export takes the place of the server. */
  useFile(assetUrls: Record<string, string>): void {
    this.kind = "file";
    this.assetUrls = assetUrls;
  }
}

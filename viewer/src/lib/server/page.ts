// What `dall` leaves in the page it serves or exports.

const TOKEN_KEY = "dall-token";

/** The token arrives once in the fragment; keep it for this tab only. */
export function takeToken(): string | null {
  const token = /^#token=([0-9a-f]+)$/.exec(location.hash)?.[1];
  if (token) {
    sessionStorage.setItem(TOKEN_KEY, token);
    history.replaceState(null, "", "#/");
  }
  return sessionStorage.getItem(TOKEN_KEY);
}

declare global {
  interface Window {
    __DALL_EXPORT__?: string;
    __DALL_ASSETS__?: Record<string, string> | string;
  }
}

/** The export a static folder carries in `data.js`, with the URLs of its assets. */
export function embeddedExport(): { text: string; assetUrls: Record<string, string> } | null {
  const text = window.__DALL_EXPORT__ ?? document.getElementById("dall-export")?.textContent;
  if (!text) return null;
  const raw = window.__DALL_ASSETS__;
  const assetUrls: Record<string, string> =
    typeof raw === "string"
      ? JSON.parse(raw)
      : (raw ?? JSON.parse(document.getElementById("dall-assets")?.textContent ?? "{}"));
  return { text, assetUrls };
}

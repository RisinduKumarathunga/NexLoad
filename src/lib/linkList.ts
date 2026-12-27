export const MAX_LINKS = 500;
export const MAX_TEXT_BYTES = 1024 * 1024;

export function httpLink(raw: string): string | null {
  const value = raw.trim();
  if (!value || value.length > 8192 || /\s/.test(value)) return null;
  try {
    const url = new URL(value);
    if (!["http:", "https:"].includes(url.protocol) || !url.hostname || url.username || url.password) return null;
    return url.href;
  } catch { return null; }
}

export function parseLinks(text: string): { links: string[]; error: string | null } {
  if (text.length > MAX_TEXT_BYTES) return { links: [], error: "The list is too large." };
  const links = new Set<string>();
  for (const line of text.split(/\r?\n/)) {
    const link = httpLink(line);
    if (link) links.add(link);
    if (links.size > MAX_LINKS) return { links: [], error: `A maximum of ${MAX_LINKS} links is allowed.` };
  }
  return { links: [...links], error: links.size ? null : "No HTTP or HTTPS links were found." };
}

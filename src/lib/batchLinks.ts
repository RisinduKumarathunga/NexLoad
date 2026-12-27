import { httpLink, MAX_LINKS, MAX_TEXT_BYTES } from "./linkList.ts";

export function expandBatch(text: string): { links: string[]; error: string | null } {
  const fail = (error: string) => ({ links: [], error });
  if (text.length > MAX_TEXT_BYTES) return fail("The batch is too large.");
  const links = new Set<string>();
  let count = 0;
  for (const raw of text.split(/\r?\n/)) {
    const line = raw.trim();
    if (!line) continue;
    const ranges = [...line.matchAll(/\[(\d+)-(\d+)\]/g)];
    if (ranges.length > 1) return fail("Use at most one numeric range per link.");
    const range = ranges[0];
    let start = 0, end = 0, width = 0;
    if (range) {
      if (range[1].length > 9 || range[2].length > 9) return fail("Range numbers may contain at most 9 digits.");
      start = Number(range[1]); end = Number(range[2]);
      width = /^0\d/.test(range[1]) || /^0\d/.test(range[2]) ? Math.max(range[1].length, range[2].length) : 0;
    }
    const size = range ? Math.abs(end - start) + 1 : 1;
    count += size;
    if (count > MAX_LINKS) return fail(`A maximum of ${MAX_LINKS} downloads is allowed.`);
    for (let i = 0; i < size; i++) {
      const number = String(start + i * (end >= start ? 1 : -1)).padStart(width, "0");
      const value = range ? line.slice(0, range.index) + number + line.slice(range.index! + range[0].length) : line;
      const link = httpLink(value);
      if (!link) return fail("Every line must be a valid HTTP or HTTPS link.");
      links.add(link);
    }
  }
  return links.size ? { links: [...links], error: null } : fail("Enter at least one link.");
}

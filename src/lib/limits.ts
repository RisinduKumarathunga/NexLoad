const MB = 1024 * 1024;

export const LIMIT_STEPS: number[] = [
  0.5 * MB,
  1 * MB,
  2 * MB,
  3 * MB,
  5 * MB,
  8 * MB,
  10 * MB,
  15 * MB,
  20 * MB,
  50 * MB,
  0,
];

export const UNLIMITED = 0;

export function limitIndex(limit: number): number {
  const exact = LIMIT_STEPS.indexOf(limit);
  if (exact !== -1) return exact;
  if (limit === UNLIMITED) return LIMIT_STEPS.length - 1;
  let best = 0;
  for (let i = 0; i < LIMIT_STEPS.length - 1; i += 1) {
    if (Math.abs(LIMIT_STEPS[i] - limit) < Math.abs(LIMIT_STEPS[best] - limit)) best = i;
  }
  return best;
}

export function limitLabel(limit: number): string {
  if (limit === UNLIMITED) return "Unlimited";
  const mb = limit / MB;
  return `${mb < 1 ? mb.toFixed(1) : Math.round(mb)} MB/s`;
}

const UNITS = ["B", "KB", "MB", "GB", "TB"];

function scale(bytes: number): { value: number; unit: string } {
  let value = Math.max(0, bytes);
  let index = 0;
  while (value >= 1024 && index < UNITS.length - 1) {
    value /= 1024;
    index += 1;
  }
  return { value, unit: UNITS[index] };
}

function trim(value: number): string {
  if (value >= 100) return Math.round(value).toString();
  if (value >= 10) return value.toFixed(1).replace(/\.0$/, "");
  return value.toFixed(1).replace(/\.0$/, "");
}

export function formatBytes(bytes: number | null): string {
  if (bytes === null) return "Unknown";
  const { value, unit } = scale(bytes);
  if (unit === "B") return `${Math.round(value)} B`;
  if (unit === "KB" || unit === "MB") return `${Math.round(value)} ${unit}`;
  return `${trim(value)} ${unit}`;
}

export function formatSpeed(bytesPerSecond: number): string {
  const { value, unit } = scale(bytesPerSecond);
  return `${trim(value)} ${unit}/s`;
}

export function splitSpeed(bytesPerSecond: number): { value: string; unit: string } {
  if (bytesPerSecond <= 0) return { value: "0", unit: "MB/s" };
  const { value, unit } = scale(bytesPerSecond);
  return { value: unit === "B" ? Math.round(value).toString() : trim(value), unit: `${unit}/s` };
}

export function progressFraction(downloaded: number, total: number | null): number {
  if (!total || total <= 0) return 0;
  return Math.min(1, Math.max(0, downloaded / total));
}

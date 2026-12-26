import type { Category } from "../types";

const EXTENSIONS: Record<Exclude<Category, "other">, string[]> = {
  videos: ["mp4", "mkv", "avi", "mov", "webm", "wmv", "flv", "m4v", "mpg", "mpeg"],
  music: ["mp3", "flac", "wav", "aac", "ogg", "m4a", "opus", "wma"],
  documents: ["pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "rtf", "odt", "epub", "csv", "md"],
  programs: ["exe", "msi", "iso", "dmg", "pkg", "deb", "rpm", "appimage", "apk"],
  compressed: ["zip", "rar", "7z", "tar", "gz", "tgz", "bz2", "xz", "zst"],
  images: ["png", "jpg", "jpeg", "gif", "webp", "svg", "bmp", "tiff", "heic", "avif"],
};

export const CATEGORY_ORDER: Exclude<Category, "other">[] = [
  "videos",
  "music",
  "documents",
  "programs",
  "compressed",
  "images",
];

export const CATEGORY_LABELS: Record<Category, string> = {
  videos: "Videos",
  music: "Music",
  documents: "Documents",
  programs: "Programs",
  compressed: "Compressed",
  images: "Images",
  other: "Other",
};

export function categoryFor(fileName: string): Category {
  const lower = fileName.toLowerCase();
  if (/\.tar\.(gz|bz2|xz|zst)$/.test(lower)) return "compressed";
  const ext = lower.includes(".") ? lower.slice(lower.lastIndexOf(".") + 1) : "";
  for (const category of CATEGORY_ORDER) {
    if (EXTENSIONS[category].includes(ext)) return category;
  }
  return "other";
}

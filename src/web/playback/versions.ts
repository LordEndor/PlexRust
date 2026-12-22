import type { MediaVersion } from "@/lib/player";

/** What the version menu and picker need from one of Plex's Media entries. */
export interface VersionMedia {
  videoResolution?: string | null;
  height?: number | null;
  bitrate?: number | null;
  videoCodec?: string | null;
  Part?: { key?: string | null }[];
}

export function versionLabel(m: VersionMedia): string {
  const r = m.videoResolution?.toLowerCase();
  const res = r === "4k" ? "4K" : r && /^\d+$/.test(r) ? `${r}p` : r ? r.toUpperCase() : m.height ? `${m.height}p` : "Unknown";
  const codec = m.videoCodec?.toUpperCase() ?? "";
  const rate = m.bitrate ? `${(m.bitrate / 1000).toFixed(1)} Mbps` : "";
  return [res, codec, rate].filter(Boolean).join(" · ");
}

export function versionList(media: VersionMedia[]): MediaVersion[] {
  return media.map((m, index) => ({ index, label: versionLabel(m) }));
}

/**
 * The version to play when none was picked. The browser build plays on a
 * 1440p monitor and anything bigger means Plex re-encoding, so it takes the
 * biggest copy that fits `maxHeight` (then the highest bitrate), or else the
 * smallest one there is.
 */
export function pickVersion(media: VersionMedia[], maxHeight: number): number {
  const playable = media.map((m, i) => ({ m, i, h: m.height ?? 0, b: m.bitrate ?? 0 })).filter((v) => v.m.Part?.[0]?.key);
  if (playable.length === 0) return 0;
  const fits = playable.filter((v) => v.h <= maxHeight);
  if (fits.length) return fits.reduce((a, v) => (v.h > a.h || (v.h === a.h && v.b > a.b) ? v : a)).i;
  return playable.reduce((a, v) => (v.h < a.h || (v.h === a.h && v.b < a.b) ? v : a)).i;
}

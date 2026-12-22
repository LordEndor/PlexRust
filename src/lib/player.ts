import { convertFileSrc, invoke } from "@tauri-apps/api/core";

export interface Marker {
  type: "intro" | "credits" | string;
  startTimeOffset: number;
  endTimeOffset: number;
  final?: boolean | null;
}

export interface Chapter {
  tag?: string | null;
  index?: number | null;
  startTimeOffset: number;
  endTimeOffset: number;
}

/** Audio and subtitle picks remembered per show (or per movie). */
export interface TrackChoice {
  audioLanguage?: string | null;
  audioTitle?: string | null;
  subtitlesOff: boolean;
  subtitleLanguage?: string | null;
  subtitleTitle?: string | null;
  subtitleForced: boolean;
}

export interface PreviewInfo {
  count: number;
  intervalMs: number;
}

/** Another episode of the show being played. */
export interface Episode {
  ratingKey: string;
  title: string;
  subtitle: string;
  thumb?: string | null;
  durationMs?: number | null;
  watched: boolean;
}

export interface PlaybackInfo {
  ratingKey: string;
  title: string;
  subtitle?: string | null;
  durationMs: number;
  viewOffsetMs: number;
  url: string;
  externalSubtitles: { url: string; title: string; language?: string | null }[];
  markers: Marker[];
  mpvPath: string;
  logPath: string;
  stripDolbyVision: boolean;
  next?: Episode | null;
  /** The episode before this one in the show. */
  previous?: Episode | null;
  /** Every later episode of the show, in order; `next` is the first. */
  queue: Episode[];
  partId?: number | null;
  hasPreviews: boolean;
  chapters: Chapter[];
  trackKey: string;
  rememberedTracks?: TrackChoice | null;
  /** Every version of the item (say 4K and 1080p); a menu shows when there are several. */
  versions: MediaVersion[];
  /** The version playing: Plex's mediaIndex. */
  mediaIndex: number;
}

export interface MediaVersion {
  index: number;
  label: string;
}

/** A subtitle Plex found online for an item. */
export interface SubtitleResult {
  key: string;
  codec?: string | null;
  language?: string | null;
  languageCode?: string | null;
  displayTitle?: string | null;
  title?: string | null;
  providerTitle?: string | null;
  score?: number | null;
  hearingImpaired?: boolean | null;
  forced?: boolean | null;
  perfectMatch?: boolean | null;
  downloaded?: boolean | null;
}

export type ExternalSubtitle = PlaybackInfo["externalSubtitles"][number];

export type PlaybackState = "playing" | "paused" | "stopped";

export const playback = {
  /** `mediaIndex` picks a version; left out, the best one is chosen. */
  info: (ratingKey: string, playlist?: string, mediaIndex?: number) =>
    invoke<PlaybackInfo>("playback_info", { ratingKey, playlist: playlist ?? null, mediaIndex: mediaIndex ?? null }),
  transcodeUrl: (ratingKey: string, maxBitrateKbps: number, resolution: string, session: string, mediaIndex = 0) =>
    invoke<string>("transcode_url", { ratingKey, maxBitrateKbps, resolution, offsetSecs: 0, session, mediaIndex }),
  stopTranscode: (session: string) => invoke<void>("stop_transcode", { session }),
  loadPreviews: (partId: number) => invoke<PreviewInfo | null>("load_previews", { partId }),
  searchSubtitles: (ratingKey: string, language: string, hearingImpaired: boolean) =>
    invoke<SubtitleResult[]>("subtitle_search", { ratingKey, language, hearingImpaired }),
  /** Resolves with every external subtitle the item has once the new one shows up. */
  downloadSubtitle: (ratingKey: string, key: string) =>
    invoke<ExternalSubtitle[]>("subtitle_download", { ratingKey, key }),
  rememberTracks: (key: string, choice: TrackChoice) => invoke<void>("remember_tracks", { key, choice }),
  report: (ratingKey: string, playbackState: PlaybackState, timeMs: number, durationMs: number) =>
    invoke<void>("report_progress", {
      ratingKey,
      playbackState,
      timeMs: Math.round(timeMs),
      durationMs: Math.round(durationMs),
    }),
};

/** URL of one seek-bar thumbnail, served from the index the player loaded. */
export function previewUrl(partId: number, frame: number) {
  return `${convertFileSrc("", "plximg")}?bif=${partId}&i=${frame}`;
}

export interface Quality {
  label: string;
  /** Undefined means play the original file. */
  kbps?: number;
  resolution?: string;
}

export const QUALITIES: Quality[] = [
  { label: "Original" },
  { label: "20 Mbps · 1080p", kbps: 20000, resolution: "1920x1080" },
  { label: "8 Mbps · 1080p", kbps: 8000, resolution: "1920x1080" },
  { label: "4 Mbps · 720p", kbps: 4000, resolution: "1280x720" },
  { label: "2 Mbps · 720p", kbps: 2000, resolution: "1280x720" },
];

export function formatTime(secs: number) {
  if (!Number.isFinite(secs) || secs < 0) secs = 0;
  const s = Math.floor(secs % 60);
  const m = Math.floor((secs / 60) % 60);
  const h = Math.floor(secs / 3600);
  const mm = h ? String(m).padStart(2, "0") : String(m);
  return `${h ? `${h}:` : ""}${mm}:${String(s).padStart(2, "0")}`;
}

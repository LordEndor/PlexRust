import { describe, expect, it } from "vitest";
import { pickVersion, versionLabel } from "./versions";

const v = (videoResolution: string, height: number, bitrate: number) => ({
  videoResolution,
  height,
  bitrate,
  videoCodec: "hevc",
  Part: [{ key: "/library/parts/1/file.mkv" }],
});

describe("pickVersion", () => {
  it("takes the biggest copy that fits the screen", () => {
    expect(pickVersion([v("4k", 2160, 40000), v("1080", 1080, 8000), v("720", 720, 3000)], 1440)).toBe(1);
  });
  it("breaks a tie on size with the higher bitrate, then the first", () => {
    expect(pickVersion([v("1080", 1080, 8000), v("1080", 1080, 12000)], 1440)).toBe(1);
    expect(pickVersion([v("1080", 1080, 8000), v("1080", 1080, 8000)], 1440)).toBe(0);
  });
  it("takes the smallest copy when none fits", () => {
    expect(pickVersion([v("4k", 2160, 60000), v("4k", 2160, 30000)], 1440)).toBe(1);
  });
  it("skips versions without a file and copes with none", () => {
    expect(pickVersion([{ ...v("1080", 1080, 9000), Part: [] }, v("720", 720, 3000)], 1440)).toBe(1);
    expect(pickVersion([], 1440)).toBe(0);
  });
});

describe("versionLabel", () => {
  it("reads like the desktop menu", () => {
    expect(versionLabel(v("4k", 2160, 40000))).toBe("4K · HEVC · 40.0 Mbps");
    expect(versionLabel(v("1080", 1080, 8500))).toBe("1080p · HEVC · 8.5 Mbps");
  });
});

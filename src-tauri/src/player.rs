//! Commands behind the player screen. mpv itself is driven from the UI via
//! tauri-plugin-mpv; Rust works out what to play and keeps Plex in sync.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use plex::{Chapter, Marker, Media, Metadata, Part, PreviewIndex, ServerConnection, SubtitleResult, TranscodeOptions};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::AppState;
use crate::commands::{CmdResult, current_server, err};
use crate::offline::OfflineState;
use crate::settings::TrackChoice;

/// Seek-bar thumbnails for recently played files, served to the UI through
/// `plximg://` (see images.rs).
#[derive(Default)]
pub struct PreviewStore {
    map: Mutex<HashMap<u64, Arc<PreviewIndex>>>,
}

impl PreviewStore {
    pub fn get(&self, part_id: u64) -> Option<Arc<PreviewIndex>> {
        self.map.lock().ok()?.get(&part_id).cloned()
    }

    fn put(&self, part_id: u64, index: Arc<PreviewIndex>) {
        let Ok(mut map) = self.map.lock() else { return };
        // A few MB each; only the file being watched matters.
        if map.len() >= 3 {
            map.clear();
        }
        map.insert(part_id, index);
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewInfo {
    count: usize,
    interval_ms: u32,
}

/// Fetches the thumbnail index for a file so the seek bar can show previews.
/// `None` when the server has none.
#[tauri::command]
pub async fn load_previews(
    state: State<'_, AppState>,
    store: State<'_, PreviewStore>,
    part_id: u64,
) -> CmdResult<Option<PreviewInfo>> {
    let index = match store.get(part_id) {
        Some(index) => index,
        None => {
            let server = current_server(&state).await?;
            let Some(index) = state.plex.preview_index(&server, part_id).await.map_err(err)? else {
                return Ok(None);
            };
            let index = Arc::new(index);
            store.put(part_id, index.clone());
            index
        }
    };
    Ok((!index.is_empty()).then(|| PreviewInfo { count: index.len(), interval_ms: index.interval_ms }))
}

/// Saves the audio and subtitle picks for a show, for its next episodes.
#[tauri::command]
pub async fn remember_tracks(state: State<'_, AppState>, key: String, choice: TrackChoice) -> CmdResult<()> {
    let mut s = state.settings.lock().await;
    s.tracks.insert(key, choice);
    s.save(&state.settings_path).map_err(err)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Subtitle {
    url: String,
    title: String,
    language: Option<String>,
}

/// An episode of the same show, or the next item of a playlist: Up Next,
/// the queue and the previous button.
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct NextUp {
    rating_key: String,
    title: String,
    subtitle: String,
    thumb: Option<String>,
    duration_ms: Option<u64>,
    watched: bool,
}

impl From<Metadata> for NextUp {
    fn from(n: Metadata) -> Self {
        Self {
            subtitle: match n.kind.as_str() {
                "episode" => episode_label(&n),
                _ => n.year.map(|y| y.to_string()).unwrap_or_default(),
            },
            watched: n.view_count.unwrap_or_default() > 0,
            duration_ms: n.duration,
            rating_key: n.rating_key,
            title: n.title,
            thumb: n.thumb,
        }
    }
}

/// One version of an item (say a 4K and a 1080p copy), for the version menu.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaVersion {
    index: usize,
    label: String,
}

fn version_label(m: &Media) -> String {
    let res = match m.video_resolution.as_deref() {
        Some("4k") => "4K".to_owned(),
        Some(r) if r.chars().all(|c| c.is_ascii_digit()) => format!("{r}p"),
        Some(r) => r.to_uppercase(),
        None => m.height.map(|h| format!("{h}p")).unwrap_or_else(|| "Unknown".into()),
    };
    let codec = m.video_codec.as_deref().map(str::to_uppercase).unwrap_or_default();
    let rate = m.bitrate.map(|b| format!("{:.1} Mbps", b as f64 / 1000.0)).unwrap_or_default();
    [res, codec, rate].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ")
}

/// The version to play when none was picked: the biggest picture, then the
/// highest bitrate. mpv plays anything, so the best copy wins. Plex lists
/// versions in no useful order, so the first one is often the smaller copy.
fn best_version(media: &[Media]) -> usize {
    media
        .iter()
        .enumerate()
        .filter(|(_, m)| m.part.first().is_some_and(|p| p.key.is_some()))
        .max_by_key(|(i, m)| (m.height.unwrap_or_default(), m.bitrate.unwrap_or_default(), std::cmp::Reverse(*i)))
        .map_or(0, |(i, _)| i)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackInfo {
    rating_key: String,
    title: String,
    /// Show and episode number for episodes, year for movies.
    subtitle: Option<String>,
    duration_ms: u64,
    view_offset_ms: u64,
    url: String,
    external_subtitles: Vec<Subtitle>,
    markers: Vec<Marker>,
    /// The mpv executable to launch.
    mpv_path: String,
    /// Where mpv writes its log, so failed playback can be diagnosed.
    log_path: String,
    /// Play only the HDR10 base layer and ignore the Dolby Vision data.
    /// Set for profile 7 (UHD Blu-ray), whose enhancement layer mpv can't
    /// use and which otherwise can leave the screen black.
    strip_dolby_vision: bool,
    next: Option<NextUp>,
    /// The episode before this one, for the previous button.
    previous: Option<NextUp>,
    /// Every episode after this one, in order; `next` is the first.
    queue: Vec<NextUp>,
    /// The file's id on the server, for seek-bar thumbnails.
    part_id: Option<u64>,
    has_previews: bool,
    chapters: Vec<Chapter>,
    /// Remembered tracks are stored under this key: the show for episodes.
    track_key: String,
    remembered_tracks: Option<TrackChoice>,
    /// Every version of the item; the menu shows only when there are several.
    versions: Vec<MediaVersion>,
    /// The version playing, an index into `versions` (Plex's mediaIndex).
    media_index: usize,
}

/// mpv ships inside the installer under `mpv/`; in development fall back to
/// whatever `mpv` is on PATH.
fn mpv_path(app: &AppHandle) -> String {
    let bundled: Option<PathBuf> = app
        .path()
        .resource_dir()
        .ok()
        .map(|d| d.join("mpv").join(if cfg!(windows) { "mpv.exe" } else { "mpv" }));
    match bundled {
        Some(p) if p.exists() => p.to_string_lossy().into_owned(),
        _ => "mpv".into(),
    }
}

fn log_path(app: &AppHandle) -> String {
    app.path()
        .app_log_dir()
        .ok()
        .and_then(|d| std::fs::create_dir_all(&d).ok().map(|_| d.join("mpv.log")))
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn episode_label(item: &Metadata) -> String {
    format!(
        "{} · S{} · E{}",
        item.grandparent_title.clone().unwrap_or_default(),
        item.parent_index.unwrap_or_default(),
        item.index.unwrap_or_default()
    )
}

#[tauri::command]
pub async fn playback_info(
    app: AppHandle,
    state: State<'_, AppState>,
    rating_key: String,
    playlist: Option<String>,
    media_index: Option<usize>,
) -> CmdResult<PlaybackInfo> {
    let server = current_server(&state).await?;
    // A downloaded copy plays from disk, and still plays when the server
    // can't be reached, from the details saved with it.
    let local = app.state::<OfflineState>().local(&server.machine_id, &rating_key).await;
    let (item, offline_only) = match (state.plex.metadata(&server, &rating_key).await, &local) {
        (Ok(Some(item)), _) => (item, false),
        (Ok(None), _) => return Err("That item no longer exists on the server".into()),
        (Err(_), Some((_, saved))) => {
            let mut item = saved.item.clone();
            item.view_offset = Some(saved.view_offset_ms);
            (item, true)
        }
        (Err(e), None) => return Err(err(e)),
    };
    // A downloaded copy is one file: the version that was downloaded.
    let media_index = match (&local, media_index) {
        (Some(_), _) => 0,
        (None, Some(i)) if i < item.media.len() => i,
        (None, _) => best_version(&item.media),
    };
    let versions = if local.is_some() {
        Vec::new()
    } else {
        item.media.iter().enumerate().map(|(index, m)| MediaVersion { index, label: version_label(m) }).collect()
    };
    let part = item
        .media
        .get(media_index)
        .and_then(|m| m.part.first())
        .ok_or("This item has no playable file")?;
    let key = part.key.as_deref().ok_or("This item has no playable file")?;

    // Without the server, only what's inside the file itself is there.
    let external_subtitles = if offline_only { Vec::new() } else { external_subtitles(&state, &server, part) };

    let strip_dolby_vision = part
        .stream
        .iter()
        .any(|s| s.stream_type == Some(1) && s.dovi_profile == Some(7));

    let track_key = item.grandparent_rating_key.clone().unwrap_or_else(|| item.rating_key.clone());

    let subtitle = match item.kind.as_str() {
        "episode" => Some(episode_label(&item)),
        _ => item.year.map(|y| y.to_string()),
    };

    // Missing episode info only costs the episode buttons and Up Next, so
    // errors are dropped. Played from a playlist, the playlist is the queue.
    let (previous, queue) = match (&playlist, item.kind.as_str()) {
        (Some(p), _) => state.plex.playlist_neighbours(&server, p, &item.rating_key).await.unwrap_or_default(),
        (None, "episode") => state.plex.episode_neighbours(&server, &item).await.unwrap_or_default(),
        _ => Default::default(),
    };
    let previous = previous.map(NextUp::from);
    let queue: Vec<NextUp> = queue.into_iter().map(NextUp::from).collect();

    Ok(PlaybackInfo {
        url: match &local {
            Some((path, _)) => path.to_string_lossy().into_owned(),
            None => state.plex.direct_url(&server, key),
        },
        rating_key: item.rating_key,
        title: item.title,
        subtitle,
        duration_ms: item.duration.unwrap_or_default(),
        view_offset_ms: item.view_offset.unwrap_or_default(),
        external_subtitles,
        markers: item.markers,
        mpv_path: mpv_path(&app),
        log_path: log_path(&app),
        strip_dolby_vision,
        next: queue.first().cloned(),
        previous,
        queue,
        part_id: part.id,
        has_previews: !offline_only && part.indexes.as_deref() == Some("sd"),
        chapters: item.chapters.clone(),
        remembered_tracks: state.settings.lock().await.tracks.get(&track_key).cloned(),
        track_key,
        versions,
        media_index,
    })
}

#[tauri::command]
pub async fn transcode_url(
    state: State<'_, AppState>,
    rating_key: String,
    max_bitrate_kbps: u32,
    resolution: String,
    offset_secs: f64,
    session: String,
    media_index: Option<usize>,
) -> CmdResult<String> {
    let server = current_server(&state).await?;
    let opts = TranscodeOptions { max_bitrate_kbps, resolution, offset_secs, session, media_index: media_index.unwrap_or(0) };
    Ok(state.plex.transcode_url(&server, &rating_key, &opts))
}

#[tauri::command]
pub async fn stop_transcode(state: State<'_, AppState>, session: String) -> CmdResult<()> {
    let server = current_server(&state).await?;
    state.plex.stop_transcode(&server, &session).await.map_err(err)
}

/// Reports playback position. On `stopped` past 90% the item is also marked
/// watched, matching Plex's own players.
#[tauri::command]
pub async fn report_progress(
    state: State<'_, AppState>,
    offline: State<'_, OfflineState>,
    rating_key: String,
    playback_state: String,
    time_ms: u64,
    duration_ms: u64,
) -> CmdResult<()> {
    let server = current_server(&state).await?;
    let watched = playback_state == "stopped" && duration_ms > 0 && time_ms * 10 >= duration_ms * 9;
    let mut sent = state
        .plex
        .timeline(&server, &rating_key, &playback_state, time_ms, duration_ms)
        .await;
    if sent.is_ok() && watched {
        sent = state.plex.scrobble(&server, &rating_key).await;
    }
    // A downloaded copy keeps its own position, and remembers to tell Plex
    // later when the server didn't hear about it now.
    offline
        .record_progress(&server.machine_id, &rating_key, time_ms, watched, sent.is_err())
        .await;
    sent.map_err(err)
}

/// Subtitle files stored next to the video (or downloaded into Plex), as
/// URLs mpv can load.
fn external_subtitles(state: &AppState, server: &ServerConnection, part: &Part) -> Vec<Subtitle> {
    part.stream
        .iter()
        .filter(|s| s.stream_type == Some(3))
        .filter_map(|s| {
            Some(Subtitle {
                url: state.plex.direct_url(server, s.key.as_deref()?),
                title: s
                    .display_title
                    .clone()
                    .or_else(|| s.title.clone())
                    .unwrap_or_else(|| "External".into()),
                language: s.language_code.clone(),
            })
        })
        .collect()
}

/// Searches the server's subtitle agents (OpenSubtitles by default) for an item.
#[tauri::command]
pub async fn subtitle_search(
    state: State<'_, AppState>,
    rating_key: String,
    language: String,
    hearing_impaired: bool,
) -> CmdResult<Vec<SubtitleResult>> {
    let server = current_server(&state).await?;
    state
        .plex
        .search_subtitles(&server, &rating_key, &language, hearing_impaired)
        .await
        .map_err(err)
}

/// Downloads a search result into Plex and waits for it to show up on the
/// item, then returns every external subtitle the item now has.
#[tauri::command]
pub async fn subtitle_download(state: State<'_, AppState>, rating_key: String, key: String) -> CmdResult<Vec<Subtitle>> {
    let server = current_server(&state).await?;
    let current = |item: Option<Metadata>| {
        item.and_then(|i| i.media.into_iter().next())
            .and_then(|m| m.part.into_iter().next())
            .map(|p| external_subtitles(&state, &server, &p))
            .unwrap_or_default()
    };
    let before = current(state.plex.metadata(&server, &rating_key).await.map_err(err)?).len();
    state.plex.download_subtitle(&server, &rating_key, &key).await.map_err(err)?;
    // Plex fetches the file in the background, usually within a few seconds.
    for _ in 0..20 {
        tokio::time::sleep(std::time::Duration::from_millis(750)).await;
        let subs = current(state.plex.metadata(&server, &rating_key).await.map_err(err)?);
        if subs.len() > before {
            return Ok(subs);
        }
    }
    Err("Plex accepted the subtitle but it didn't appear on the item. Try again in a moment.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn media(res: &str, height: u32, bitrate: u32) -> Media {
        Media {
            video_resolution: Some(res.into()),
            height: Some(height),
            bitrate: Some(bitrate),
            video_codec: Some("hevc".into()),
            part: vec![Part { key: Some("/library/parts/1/file.mkv".into()), ..Default::default() }],
            ..Default::default()
        }
    }

    #[test]
    fn best_version_prefers_the_biggest_picture() {
        let list = [media("1080", 1080, 8000), media("4k", 2160, 40000), media("720", 720, 3000)];
        assert_eq!(best_version(&list), 1);
        // Same size: the higher bitrate; a tie keeps the first.
        let list = [media("1080", 1080, 8000), media("1080", 1080, 12000)];
        assert_eq!(best_version(&list), 1);
        let list = [media("1080", 1080, 8000), media("1080", 1080, 8000)];
        assert_eq!(best_version(&list), 0);
        assert_eq!(best_version(&[]), 0);
    }

    #[test]
    fn version_labels_read_well() {
        assert_eq!(version_label(&media("4k", 2160, 40000)), "4K · HEVC · 40.0 Mbps");
        assert_eq!(version_label(&media("1080", 1080, 8500)), "1080p · HEVC · 8.5 Mbps");
    }
}

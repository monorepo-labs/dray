/// Which file paths an agent's message draws as a picture or a video.
///
/// By extension alone, as `files.rs` judges them, since a message is drawn
/// without asking the disk anything. The video set is `is_video`'s, the
/// containers the webview plays; the picture set is the one every client draws.
const IMAGE = /\.(png|jpe?g|gif|webp)$/i;
const VIDEO = /\.(mp4|m4v|mov|webm)$/i;

export type MediaKind = "image" | "video";

/// What `path` would draw as, or `null` for any other file. A bare extension
/// (`.png`) names no file.
export function mediaKind(path: string): MediaKind | null {
  const name = path.slice(path.lastIndexOf("/") + 1);
  if (/^\.[^.]*$/.test(name)) return null;
  if (IMAGE.test(name)) return "image";
  if (VIDEO.test(name)) return "video";
  return null;
}

/// Where `dray browser record` and `dray video add` write, the one place the
/// asset protocol and `/file` serve a video from without being asked first.
/// Any home, since `DRAY_HOME` moves it.
export const RECORDING = /\/browser(-dev)?\/recordings\/[^/]+\/[^/]+\.mp4$/;
/// A screenshot `dray image add` filed there, or a picture a remote task's
/// report named, copied there (remote_reports.rs).
export const SCREENSHOT = /\/browser(-dev)?\/recordings\/[^/]+\/[^/]+\.(png|jpg|gif|webp)$/;

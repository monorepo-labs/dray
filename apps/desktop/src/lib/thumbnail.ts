/// How long one picture or recording may take before its thumbnail is given up.
const GIVE_UP_MS = 8000;

/// Past a recording's start, where its first frame is: an iOS simulator
/// recording's lands at ~0.095s, and a seek to just past zero draws nothing there.
const FIRST_FRAME = 0.1;

/// The step between a picture and its thumbnail, in px. No larger: measured in
/// WebKitGTK, drawing a picture into a 2D canvas over 128px a side keeps about
/// 10MB per picture after the canvas is gone, which a 128px one does not.
const SCRATCH = 128;

/// The thumbnail being drawn, so the one after it waits: each holds its
/// picture's full-size decode until it is drawn, and one at a time keeps that
/// to a single picture's worth however long the list.
let chain: Promise<unknown> = Promise.resolve();

/// Draws `src`, or a recording's first frame, cropped square into `canvas` at
/// the canvas's own size, then lets the full-size copy go. The canvas is what
/// stays: 4 bytes a pixel of a box a list row's height, not of the picture.
///
/// An element off the page rather than `fetch` and `createImageBitmap`: a
/// picture's server answers without CORS headers, which would refuse the read,
/// while a cross-origin draw only taints a canvas nothing reads back.
///
/// Resolves false where it could not draw, or was cancelled through `signal`.
export function drawThumbnail(
  canvas: HTMLCanvasElement,
  src: string,
  video: boolean,
  signal: AbortSignal,
): Promise<boolean> {
  const run = chain.then(() => (signal.aborted ? false : (video ? drawFrame : drawPicture)(canvas, src, signal)));
  chain = run.catch(() => {});
  return run.catch(() => false);
}

async function drawPicture(canvas: HTMLCanvasElement, src: string, signal: AbortSignal): Promise<boolean> {
  const img = new Image();
  img.decoding = "async";
  img.src = src;
  try {
    await within(img.decode(), signal);
    return cover(canvas, img, img.naturalWidth, img.naturalHeight);
  } finally {
    // The decode belongs to this element; dropping its source is what frees it.
    img.src = "";
  }
}

async function drawFrame(canvas: HTMLCanvasElement, src: string, signal: AbortSignal): Promise<boolean> {
  const video = document.createElement("video");
  video.muted = true;
  video.playsInline = true;
  video.preload = "auto";
  video.src = src;
  try {
    await within(once(video, "loadeddata"), signal);
    const start = video.seekable.length > 0 ? video.seekable.start(0) : 0;
    const end = Number.isFinite(video.duration) ? video.duration : Infinity;
    video.currentTime = Math.min(start + FIRST_FRAME, (start + end) / 2);
    await within(once(video, "seeked"), signal);
    return cover(canvas, video, video.videoWidth, video.videoHeight);
  } finally {
    // A media element keeps its decoder until its source is taken and it loads again.
    video.removeAttribute("src");
    video.load();
  }
}

/// Fills the canvas with the middle square of a `w`×`h` source, as `object-cover` would.
///
/// Through a `SCRATCH` square, halved down from there: one draw straight to a
/// list row's size samples a few source pixels per target pixel, which turns a
/// page of text into speckle.
function cover(canvas: HTMLCanvasElement, source: CanvasImageSource, w: number, h: number): boolean {
  const ctx = canvas.getContext("2d");
  if (!ctx || !w || !h) return false;
  const side = Math.min(w, h);
  const x = (w - side) / 2;
  const y = (h - side) / 2;
  const scratch = document.createElement("canvas");
  const sctx = scratch.getContext("2d");
  if (!sctx || side <= SCRATCH || canvas.width >= SCRATCH) {
    ctx.imageSmoothingQuality = "high";
    ctx.drawImage(source, x, y, side, side, 0, 0, canvas.width, canvas.height);
    return true;
  }
  scratch.width = scratch.height = SCRATCH;
  sctx.imageSmoothingQuality = "high";
  sctx.drawImage(source, x, y, side, side, 0, 0, SCRATCH, SCRATCH);
  let at = SCRATCH;
  // Each pass replaces what it lands on, or a transparent picture shows the
  // larger pass under it.
  sctx.globalCompositeOperation = "copy";
  for (; at / 2 >= canvas.width; at /= 2) sctx.drawImage(scratch, 0, 0, at, at, 0, 0, at / 2, at / 2);
  ctx.drawImage(scratch, 0, 0, at, at, 0, 0, canvas.width, canvas.height);
  scratch.width = scratch.height = 0;
  return true;
}

function once(el: HTMLMediaElement, event: string): Promise<void> {
  return new Promise((resolve, reject) => {
    el.addEventListener(event, () => resolve(), { once: true });
    el.addEventListener("error", () => reject(new Error(`could not load ${el.src}`)), { once: true });
  });
}

/// `work`, or a rejection on cancel or on taking too long.
function within<T>(work: Promise<T>, signal: AbortSignal): Promise<T> {
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error("thumbnail timed out")), GIVE_UP_MS);
    const abort = () => reject(new Error("thumbnail cancelled"));
    signal.addEventListener("abort", abort, { once: true });
    work.then(resolve, reject).finally(() => {
      clearTimeout(timer);
      signal.removeEventListener("abort", abort);
    });
  });
}

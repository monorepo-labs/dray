/// A canvas painted into the page like any other content. The browser's own
/// choice is a GPU layer, which recomposites the page for as little as a blink
/// of the caret, and which WebKitGTK blanks once its page has been hidden.
export function flatContext(canvas: HTMLCanvasElement): CanvasRenderingContext2D {
  return canvas.getContext("2d", { willReadFrequently: true })!;
}

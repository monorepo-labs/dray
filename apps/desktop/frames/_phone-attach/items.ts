import { cart, checkout, recording, sketch } from "./pictures";

/// One thing picked. `state` is missing once it is up.
export type Item = {
  name: string;
  src?: string;
  /// A video's length.
  length?: string;
  /// Megabytes, drawn only where that is too many.
  size?: number;
  state?: "uploading" | "failed" | "large";
  progress?: number;
};

export const CHECKOUT: Item = { name: "IMG_2043.jpg", src: checkout };
export const CART: Item = { name: "IMG_2044.jpg", src: cart };
export const SKETCH: Item = { name: "IMG_2047.jpg", src: sketch };
export const VIDEO: Item = { name: "IMG_2051.mov", src: recording, length: "0:14" };
export const SPEC: Item = { name: "checkout-spec.pdf" };
export const LOG: Item = { name: "server.log" };

export const PICKED = [CHECKOUT, CART, SKETCH, VIDEO, SPEC];

import { hubImage, OG_SIZE } from "@/lib/vs-og";

export const size = OG_SIZE;
export const contentType = "image/png";
export const alt = "Dray compared with T3 Code, Conductor, Orca, Herdr and Capy";

export default function Image() {
  return hubImage();
}

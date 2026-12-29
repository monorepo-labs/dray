import Page from "../_whats-new-feed/page";
import picture from "../_whats-new-feed/pictures/one-place.png";
import "../_whats-new-feed/line.css";

export const frame = { id: "XOuXj", title: "C All in one place on What's New", width: 1440, height: 900, of: "whats-new-feed/one-place" };

export default function Frame() {
  return <Page picture={picture} />;
}

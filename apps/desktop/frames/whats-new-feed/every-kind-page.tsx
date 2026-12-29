import Page from "../_whats-new-feed/page";
import picture from "../_whats-new-feed/pictures/every-kind.png";
import "../_whats-new-feed/line.css";

export const frame = { id: "vtpRb", title: "B Every kind on What's New", width: 1440, height: 900, of: "whats-new-feed/every-kind" };

export default function Frame() {
  return <Page picture={picture} />;
}

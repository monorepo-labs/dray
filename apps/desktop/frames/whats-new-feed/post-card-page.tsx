import Page from "../_whats-new-feed/page";
import picture from "../_whats-new-feed/pictures/post-card.png";

export const frame = { id: "3NjL2", title: "D Post card, alone on What's New", width: 1440, height: 900, of: "whats-new-feed/post-card" };

export default function Frame() {
  return <Page picture={picture} title="Feed: everything that needs you, in one place" action="Turn it on" />;
}

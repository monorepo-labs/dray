import Page from "../_whats-new-feed/page";
import picture from "../_whats-new-feed/pictures/post-stack.png";

export const frame = { id: "8o9So", title: "E Post card, in a feed on What's New", width: 1440, height: 900, of: "whats-new-feed/post-stack" };

export default function Frame() {
  return <Page picture={picture} title="Feed: everything that needs you, in one place" action="Turn it on" />;
}

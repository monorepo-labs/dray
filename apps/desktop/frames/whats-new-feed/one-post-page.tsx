import Page from "../_whats-new-feed/page";
import picture from "../_whats-new-feed/pictures/one-post.png";

export const frame = { id: "54Rw0", title: "A One post on What's New", width: 1440, height: 900, of: "whats-new-feed/one-post" };

export default function Frame() {
  return <Page picture={picture} />;
}

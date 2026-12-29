import Timeline from "../_feed4/timeline";

export const frame = { id: "FcKs2", title: "A3 Timeline, ghost Like and Reply", width: 1440, height: 900, of: "frame:feed/timeline" };

// The reply open on the first post, everything else at rest.
const START = { migrate: { replying: true, draft: "Is this the staging database?" } };

export default function Frame() {
  return <Timeline start={START} />;
}

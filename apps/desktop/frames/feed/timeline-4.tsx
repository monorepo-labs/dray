import { CSV, LAUNCH, MIGRATE, NUMBERS, PORTAL, PRICING, REMINDERS, SIGNIN } from "../_feed2/data";
import { EVEN } from "../_feed6/size";
import Timeline from "../_feed6/timeline";

export const frame = { id: "KrBtR", title: "A4 Timeline", width: 1440, height: 1000, of: "frame:feed/timeline", status: "final" };

// One of every kind within the first screen, the reply open on the first.
const POSTS = [MIGRATE, PRICING, REMINDERS, NUMBERS, PORTAL, SIGNIN, LAUNCH, CSV];
const START = { [MIGRATE.id]: { replying: true, draft: "Is this the staging database?" } };

export default function Frame() {
  return <Timeline posts={POSTS} start={START} size={EVEN} tall="[&>div]:h-[1000px]!" data-mirror-edits={{
    "[migrate] SizedPost #h8GC7eJe7K / Actions #xEqrGgF9gu / ReplyBox #rA3hsNoDa0": {
      className: "h-9 rounded-lg",
    },
  }} />;
}

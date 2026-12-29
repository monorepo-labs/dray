import Timeline from "../_feed3/timeline";

export const frame = { id: "xkLDu", title: "A3 Timeline", width: 1440, height: 900, of: "frame:feed/timeline" };

// The reply open on the first post, everything else at rest.
const START = { migrate: { replying: true, draft: "Is this the staging database?" } };

export default function Frame() {
  return <Timeline start={START} data-mirror-edits={{
    '[portal] TimelinePost #0nDfdzZphB / Actions #9Qvwkxsxjt / Button "Like" #PD8lVneL71': {
      className: "border-0",
      props: { variant: "ghost" },
    },
    '[portal] TimelinePost #0nDfdzZphB / Actions #9Qvwkffljt / Button with "Reply" #lXSlVNbmf4': {
      props: { variant: "ghost" },
    },
  }} />;
}

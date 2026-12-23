import { MANY } from "../_issue-trackers/data";
import { IssueRow } from "../_issue-trackers/issues";
import { Foot } from "../_issue-trackers/long";
import { Board, Shot } from "../_issue-trackers/shell";

export const frame = { id: "HeV1z", title: "5 Long list / The end of the list", width: 1000 };

const ENDS = [
  ["loading", "The next 100 on their way", 97],
  ["failed", "The next 100 didn't come", 197],
  ["end", "Nothing left to load", 309],
] as const;

export default function LongListEnds() {
  return (
    <Board>
      {ENDS.map(([state, caption, from]) => (
        <Shot key={state} caption={caption} className="w-full">
          <div className="@container overflow-hidden rounded-xl border border-border">
            {MANY.slice(from, from + 3).map((issue) => (
              <IssueRow key={issue.id} issue={issue} faces />
            ))}
            <Foot state={state} shown={MANY.length} />
          </div>
        </Shot>
      ))}
    </Board>
  );
}

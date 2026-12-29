// Mark as read, after Reply on finished work. It clears the post at once and
// tells nobody.
import { createContext, useContext } from "react";

import { Button } from "@/components/ui/button";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";

import type { Post } from "../_feed/data";
import { asks } from "../_feed/feed";
import type { Feed } from "../_feed2/feed";
import { Glyphs } from "./glyphs";
import type { Size } from "./size";

type Place = "row" | "line";

/// `line`, the end of the name line, was tried and not picked. Only the frame
/// that compares the two sets it.
export const ReadPlace = createContext<Place>("row");

export default function MarkRead({ post, feed, place, size }: { post: Post; feed: Feed; place: Place; size?: Size }) {
  const { Read } = useContext(Glyphs);
  if (useContext(ReadPlace) !== place || asks(post)) return null;
  const read = () => feed.read(post.id);
  if (place === "row")
    return (
      <Button variant="ghost" onClick={read} className={size?.wide}>
        <Read className="text-muted-foreground" />
        Mark as read
      </Button>
    );
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        {/* Taller than its line, and pulled out so its glyph ends where the post does. */}
        <Button variant="ghost" size="icon-sm" aria-label="Mark as read" onClick={read} className="-my-1 -mr-1.5 -ml-2.5 text-muted-foreground">
          <Read />
        </Button>
      </TooltipTrigger>
      <TooltipContent>Mark as read</TooltipContent>
    </Tooltip>
  );
}

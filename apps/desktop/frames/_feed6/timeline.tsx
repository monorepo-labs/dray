// The whole Feed at one size.
import { cn } from "@/lib/utils";

import type { Post } from "../_feed/data";
import { Empty, Leaving } from "../_feed/feed";
import Shell from "../_feed/shell";
import { useFeed, type Start } from "../_feed2/feed";
import SizedPost from "./post";
import type { Size } from "./size";

/// `tall` makes the window higher than the usual 900. `still` stops the clock,
/// and a post halfway through leaving, for a frame of one moment.
export default function Timeline({ posts, start, size, tall, still }: { posts: Post[]; start?: Start; size: Size; tall?: string; still?: boolean }) {
  const feed = useFeed(posts, start, still);
  return (
    <div className={tall}>
      <Shell on="feed" waiting={feed.waiting} asking={feed.asking}>
        {feed.posts.length === 0 ? (
          <Empty />
        ) : (
          <div className="min-h-0 flex-1 overflow-y-auto">
            <div className="mx-auto w-full max-w-[600px] pt-3 pb-10">
              {feed.posts.map((post) => (
                <Leaving key={post.id} on={feed.of(post.id).leaving && !still}>
                  <div className={cn(still && feed.of(post.id).leaving && "max-h-[200px] overflow-hidden opacity-35")}>
                    <SizedPost post={post} feed={feed} size={size} className="pb-12" />
                  </div>
                </Leaving>
              ))}
            </div>
          </div>
        )}
      </Shell>
    </div>
  );
}

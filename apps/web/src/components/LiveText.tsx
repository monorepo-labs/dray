/// Text that shares its parent with other nodes and changes, or whose
/// neighbours do, while the page is open. A browser's translate swaps every
/// text node for its own `<font>`, so React later removing that node, or
/// inserting beside it, throws and takes the page down. Translate leaves this
/// span alone, which gives React a node that is still there.
export function LiveText({ children }: { children: string | number }) {
  return <span>{children}</span>;
}

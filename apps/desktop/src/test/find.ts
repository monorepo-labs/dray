import { isValidElement, type ReactElement } from "react";

type Props = Record<string, unknown>;

/// The first element in `tree` whose props `match`, for reading and pressing
/// what a component drew without a DOM to draw it in.
export function find(tree: unknown, match: (props: Props) => boolean): Props | null {
  if (Array.isArray(tree)) {
    for (const child of tree) {
      const found = find(child, match);
      if (found) return found;
    }
    return null;
  }
  if (!isValidElement(tree)) return null;
  const { props } = tree as ReactElement<Props>;
  return match(props) ? props : find(props.children, match);
}

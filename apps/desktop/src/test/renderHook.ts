import { act, createElement } from "react";

/// Runs a hook in the real React with no DOM behind it: the component draws
/// nothing, so the root only needs an element to hang its listeners on.
export async function renderHook<P, R>(hook: (props: P) => R, initial: P) {
  const page = { nodeType: 9, addEventListener() {}, removeEventListener() {} };
  const element = { ...page, nodeType: 1, nodeName: "DIV", tagName: "DIV", ownerDocument: page };
  Object.assign(globalThis, {
    IS_REACT_ACT_ENVIRONMENT: true,
    window: globalThis,
    document: page,
    HTMLIFrameElement: class {},
  });
  const { createRoot } = await import("react-dom/client");

  const seen: R[] = [];
  function Host({ props }: { props: P }) {
    seen.push(hook(props));
    return null;
  }

  const root = createRoot(element as unknown as Element);
  const rerender = (props: P) => act(async () => root.render(createElement(Host, { props })));
  await rerender(initial);

  return {
    /// What the hook last answered.
    now: () => seen[seen.length - 1],
    rerender,
    unmount: () => act(async () => root.unmount()),
  };
}

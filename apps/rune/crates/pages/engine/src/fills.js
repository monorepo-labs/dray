// Ours, ahead of each extension's own scripts and in their world: it says that a field is about to
// be filled before it is, so no agent can have seen it (`fills.rs`).
(() => {
  // It comes again with each script an extension runs in a page by itself.
  if (globalThis.__drayFills) return;
  const say = console.debug.bind(console, "dray-fill");
  const input = HTMLInputElement.prototype;
  const value = Object.getOwnPropertyDescriptor(input, "value");
  const read = (el) => value.get.call(el);
  const plain = ["button", "checkbox", "color", "file", "hidden", "image", "radio", "range", "reset", "submit"];
  const filled = new Set();
  const secrets = new Set();
  // Whether anything may be filled, which it may not where an agent's script runs. The engine says,
  // a moment after this runs.
  let open;
  const early = [];
  let held = false;
  let watch;

  const inside = (el) => {
    try {
      return chrome.dom?.openOrClosedShadowRoot(el) ?? el.shadowRoot;
    } catch {
      // The extension was turned off, and its scripts are here until the page loads again.
      return el.shadowRoot;
    }
  };
  const fields = (root, deep) => {
    const found = [...root.querySelectorAll("input, textarea")];
    if (deep) {
      for (const el of root.querySelectorAll("*")) {
        const inner = el instanceof HTMLElement && inside(el);
        if (inner) found.push(...fields(inner, true));
      }
    }
    return found;
  };
  const has = (el) => secrets.has(el instanceof HTMLInputElement ? read(el) : el.value);
  // A short or plain word is on many a page that shows no password.
  const telling = (word) => word.length > 7 && /[^a-z]/i.test(word);
  const shown = () => {
    const page = document.documentElement?.outerHTML ?? "";
    const words = [...secrets].filter(telling);
    return words.some((word) => page.includes(word) || location.href.includes(encodeURIComponent(word)));
  };
  const holds = (whole) => {
    for (const el of filled) if (el.isConnected && read(el)) return true;
    return fields(document, whole).some(has) || (whole && shown());
  };
  const look = (whole) => {
    // It takes the closer look to say that a page is clean, and either to say that it isn't.
    const now = holds(whole || held);
    if (now !== held) say((held = now) ? "filled" : "gone");
  };
  const fill = (el, next, set) => {
    if (!(el instanceof HTMLInputElement) || plain.includes(el.type) || !next || next === read(el)) return set();
    if (open === undefined) {
      return void early.push(() => {
        fill(el, next, set);
        el.dispatchEvent(new Event("input", { bubbles: true }));
      });
    }
    if (!open) return void say("refused");
    filled.add(el);
    const secret = el.type === "password" || /password|one-time-code|cc-/.test(el.autocomplete);
    if (secret) secrets.add(next);
    held = true;
    say("filled", secret ? el.name : "");
    watch ??= setInterval(look, 250);
    return set();
  };

  const wrap = (of, name, text) => {
    const own = of[name];
    of[name] = {
      [name](...args) {
        const [el, next] = text(this, args);
        return fill(el, next, () => own.apply(this, args));
      },
    }[name];
  };
  const property = (name, of) => {
    const set = function (next) {
      return fill(this, next === null ? "" : `${next}`, () => of.set.call(this, next));
    };
    Object.defineProperty(input, name, { ...of, set });
  };
  property("value", value);
  property("defaultValue", Object.getOwnPropertyDescriptor(input, "defaultValue"));
  wrap(input, "setRangeText", (el, [text]) => [el, `${text}`]);
  wrap(Element.prototype, "setAttribute", (el, [name, text]) => [`${name}`.toLowerCase() === "value" && el, `${text}`]);
  wrap(Document.prototype, "execCommand", (page, [, , text]) => {
    let el = page.activeElement;
    while (el?.shadowRoot?.activeElement) el = el.shadowRoot.activeElement;
    return [el, text ? `${text}` : ""];
  });

  const up = () => say("up", held, filled.size > 0);
  // A page that comes back from the page cache is the one that was filled.
  addEventListener("pageshow", (e) => e.isTrusted && e.persisted && up());
  const allow = (on) => {
    open = on;
    for (const go of early.splice(0)) go();
  };
  Object.defineProperty(globalThis, "__drayFills", {
    value: Object.freeze({ allow, look: () => filled.size && look(true) }),
  });
  up();
})();

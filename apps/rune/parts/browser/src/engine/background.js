(() => {
  if (window.__drayBg) return window.__drayBg();
  const c = document.createElement("canvas");
  c.width = c.height = 1;
  const x = c.getContext("2d", { willReadFrequently: true });
  const rgb = (v) => {
    x.clearRect(0, 0, 1, 1);
    x.fillStyle = "rgba(0,0,0,0)";
    x.fillStyle = v;
    x.fillRect(0, 0, 1, 1);
    const d = x.getImageData(0, 0, 1, 1).data;
    return d[3] > 200 ? [d[0], d[1], d[2]] : null;
  };
  const scheme = matchMedia("(prefers-color-scheme: dark)");
  let last = "";
  const report = () => {
    let found = null;
    for (let el = document.elementFromPoint(innerWidth / 2, 1); el && !found; el = el.parentElement)
      found = rgb(getComputedStyle(el).backgroundColor);
    const dark = scheme.matches && /dark/.test(getComputedStyle(document.documentElement).colorScheme);
    const next = JSON.stringify(found || (dark ? [18, 18, 18] : [255, 255, 255]));
    if (next === last) return;
    last = next;
    console.log("__dray_bg__" + next);
  };
  // Pages restyle a beat after the signal, and often through a transition.
  let timer = 0;
  const soon = () => {
    clearTimeout(timer);
    timer = setTimeout(report, 300);
  };
  scheme.addEventListener("change", soon);
  const watch = new MutationObserver(soon);
  const opts = { attributes: true, attributeFilter: ["class", "style", "data-theme", "data-mode"] };
  watch.observe(document.documentElement, opts);
  if (document.body) watch.observe(document.body, opts);
  window.__drayBg = report;
  report();
})();

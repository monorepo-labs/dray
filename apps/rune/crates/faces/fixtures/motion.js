// Wrote motion.json, in the console of a page mounting six of the React app's faces:
// <BotFace seed="ghost-7" state pace motion rareBlink />, each as CASES has it.
const CASES = [
  ["alive", 0, "full", false],
  ["alive", 0.5, "full", false],
  ["alive", 1, "full", true],
  ["alive", 0.8, "subtle", false],
  ["working", 0.5, "full", false],
  ["working", 0.5, "subtle", true],
];
const short = (v) => Math.round(v * 1e4) / 1e4;
const all = document.getAnimations().filter((a) => a instanceof CSSAnimation);
all.forEach((a) => a.pause());
const faces = [...document.querySelectorAll("svg.bot-face")].map((svg, i) => {
  const [state, pace, motion, rare] = CASES[i];
  const at = (q) => new DOMMatrix(getComputedStyle(svg.querySelector(q)).transform);
  const frames = [];
  for (let t = 0; t < 11; t += 0.17) {
    all.forEach((a) => (a.currentTime = t * 1000));
    const dots = [...svg.querySelectorAll(".bf-dot")].flatMap((dot) => {
      const css = getComputedStyle(dot);
      return [short(new DOMMatrix(css.transform).f), short(+css.opacity)];
    });
    const moved = [at(".bf-breathe").a, at(".bf-glance").e, at(".bf-blink").d].map(short);
    frames.push([short(t), ...moved, ...(state === "working" ? dots : [])]);
  }
  return { pace: state === "working" ? null : pace, subtle: motion === "subtle", rare, frames };
});
JSON.stringify(faces);

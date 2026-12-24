// Writes crates/faces/src/generated.rs from the React app's own shapes and
// colours: node scripts/faces.mjs
import { readFileSync, writeFileSync } from "node:fs";
import { stripTypeScriptTypes } from "node:module";

const lib = new URL("../../desktop/src/lib/", import.meta.url);
const load = (name) =>
  import(`data:text/javascript,${encodeURIComponent(stripTypeScriptTypes(readFileSync(new URL(name, lib), "utf8")))}`);
const { SHAPE_PATHS, EYES } = await load("botShapes.ts");
const { COLOURS, SHAPES } = await load("botAvatar.ts");

const n = (v) => (Number.isInteger(v) ? `${v}.0` : `${v}`);
const hex = (fill) => `0x${fill.slice(1)}`;
const shape = (name) => {
  const e = EYES[name];
  return `    Shape {\n        name: "${name}",\n        eyes: [${n(e.width)}, ${n(e.height)}, ${n(e.gap)}, ${n(e.centre)}],\n        path: "${SHAPE_PATHS[name]}",\n    },`;
};
const out = `// Written by scripts/faces.mjs from the React app. Do not edit.
use crate::{Colour, Shape};

#[rustfmt::skip]
pub const SHAPES: [Shape; ${SHAPES.length}] = [
${SHAPES.map(shape).join("\n")}
];

#[rustfmt::skip]
pub const COLOURS: [Colour; ${COLOURS.length}] = [
${COLOURS.map((c) => `    Colour { name: "${c.name}", label: "${c.label}", hue: ${n(c.hue)}, fill: ${hex(c.fill)} },`).join("\n")}
];
`;
writeFileSync(new URL("../crates/faces/src/generated.rs", import.meta.url), out);

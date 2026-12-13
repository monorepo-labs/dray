/// A face's pick, as the app stores it: a shape by name, a hue in degrees, and
/// a colour by name where one was picked.
export type BotAvatar = { shape: string; hue: number; colour?: string };

/// Every shape a face can take, in picker order (#2034).
export const SHAPES = ["round", "boxy", "capsule", "nub", "cloud", "hexagon", "triangle", "clover", "ghost", "brain"] as const;

export type ShapeName = (typeof SHAPES)[number];

/// Shapes no longer drawn, and the one a bot saved with them now takes.
const RETIRED: Record<string, ShapeName> = { organic: "round", sun: "nub" };

/// The shape a face is drawn as: its own, its heir's if retired, or round for
/// a name this build cannot draw.
export function shapeOf(avatar: BotAvatar): ShapeName {
  const shape = avatar.shape;
  return (SHAPES as readonly string[]).includes(shape) ? (shape as ShapeName) : (RETIRED[shape] ?? "round");
}

/// The picker's colours, flat fills in Yogesh's palette order. `hue` is what a
/// build from before colour names draws each with, and what a pick writes
/// beside the name: the colour's own for the eight Blobatar offered, the
/// nearest of those for white, brown, yellow and grey.
export const COLOURS = [
  { name: "white", label: "White", hue: 250, fill: "#ffffff" },
  { name: "brown", label: "Brown", hue: 50, fill: "#996e42" },
  { name: "red", label: "Red", hue: 25, fill: "#e84447" },
  { name: "orange", label: "Orange", hue: 50, fill: "#e87031" },
  { name: "amber", label: "Amber", hue: 80, fill: "#e9993a" },
  { name: "yellow", label: "Yellow", hue: 80, fill: "#f8d648" },
  { name: "green", label: "Green", hue: 145, fill: "#5ac078" },
  { name: "teal", label: "Teal", hue: 185, fill: "#55b5a4" },
  { name: "blue", label: "Blue", hue: 250, fill: "#3e82f4" },
  { name: "purple", label: "Purple", hue: 295, fill: "#895df3" },
  { name: "pink", label: "Pink", hue: 340, fill: "#e74897" },
  { name: "grey", label: "Grey", hue: 250, fill: "#777777" },
] as const;

export type Colour = (typeof COLOURS)[number];

/// The colours a hue alone stands for: the eight a face could be before
/// colour names, which saved only the hue.
const BY_HUE = new Set(["red", "orange", "amber", "green", "teal", "blue", "purple", "pink"]);

/// A face's colour: its name where it has one, else the colour its hue was
/// picked as, else none, for a hue given in degrees to `dray bot new`.
export function colourOf(avatar: BotAvatar): Colour | undefined {
  const named = avatar.colour && COLOURS.find((c) => c.name === avatar.colour);
  return named || COLOURS.find((c) => BY_HUE.has(c.name) && c.hue === avatar.hue);
}

/// The body's fill: the palette's own, or near its lightness for a bare hue.
export function bodyColour(avatar: BotAvatar): string {
  return colourOf(avatar)?.fill ?? `oklch(0.68 0.15 ${avatar.hue})`;
}

/// What picking `colour` writes: its name, and its hue for older builds.
export function withColour(avatar: BotAvatar, colour: Colour): BotAvatar {
  return { ...avatar, hue: colour.hue, colour: colour.name };
}

export const DEFAULT_AVATAR: BotAvatar = { shape: "round", hue: 250, colour: "white" };

/// A face for something with no pick of its own, such as a task a bot started:
/// a shape and colour from the seed.
export function seededAvatar(seed: string): BotAvatar {
  let hash = 0;
  for (const ch of seed) hash = (Math.imul(hash, 31) + ch.charCodeAt(0)) >>> 0;
  // Mixed before use: ids that differ only at the end move the low bits
  // alone, and unmixed every one of them drew the same colour.
  hash = Math.imul(hash ^ (hash >>> 16), 0x45d9f3b) >>> 0;
  hash = (hash ^ (hash >>> 16)) >>> 0;
  const colour = COLOURS[(hash >>> 8) % COLOURS.length];
  return { shape: SHAPES[hash % SHAPES.length], hue: colour.hue, colour: colour.name };
}

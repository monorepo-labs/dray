import { readFileSync } from "node:fs";

import { describe, expect, it } from "vitest";

import { COLOURS, SHAPES, bodyColour, colourOf, seededAvatar, shapeOf, withColour } from "@/lib/botAvatar";
import { EYES, SHAPE_PATHS } from "@/lib/botShapes";

describe("SHAPES", () => {
  it("draws every shape it offers", () => {
    for (const shape of SHAPES) {
      expect(SHAPE_PATHS[shape]).toBeTruthy();
      expect(EYES[shape].height).toBeGreaterThan(0);
    }
  });

  it("draws a retired shape as its heir, and an unknown one as round", () => {
    expect(shapeOf({ shape: "organic", hue: 25 })).toBe("round");
    expect(shapeOf({ shape: "sun", hue: 25 })).toBe("nub");
    expect(shapeOf({ shape: "droplet", hue: 25 })).toBe("round");
    expect(shapeOf({ shape: "ghost", hue: 25 })).toBe("ghost");
  });
});

describe("colourOf", () => {
  it("reads a face saved before colour names off its hue", () => {
    expect(colourOf({ shape: "round", hue: 185 })?.name).toBe("teal");
    expect(colourOf({ shape: "round", hue: 50 })?.name).toBe("orange");
    expect(colourOf({ shape: "round", hue: 250 })?.name).toBe("blue");
  });

  it("takes a colour's name over its hue", () => {
    expect(colourOf({ shape: "round", hue: 80, colour: "yellow" })?.name).toBe("yellow");
    expect(colourOf({ shape: "round", hue: 250, colour: "grey" })?.name).toBe("grey");
  });

  it("names no colour for a bare hue, and paints it near the palette's lightness", () => {
    expect(colourOf({ shape: "round", hue: 200 })).toBeUndefined();
    expect(bodyColour({ shape: "round", hue: 200 })).toBe("oklch(0.68 0.15 200)");
  });

  it("writes the hue an older build draws beside a picked name", () => {
    const yellow = COLOURS.find((c) => c.name === "yellow")!;
    expect(withColour({ shape: "round", hue: 25 }, yellow)).toEqual({ shape: "round", hue: 80, colour: "yellow" });
  });
});

describe("seededAvatar", () => {
  it("gives ids differing only at the end different colours", () => {
    const colours = new Set(Array.from({ length: 9 }, (_, i) => seededAvatar(`01a1d000-0000-7000-8000-00000000000${i}`).colour));
    expect(colours.size).toBeGreaterThan(3);
  });

  it("only ever picks a shape and colour it draws", () => {
    for (let i = 0; i < 200; i++) {
      const face = seededAvatar(`seed-${i}`);
      expect(SHAPES).toContain(face.shape);
      expect(colourOf(face)?.name).toBe(face.colour);
    }
  });
});

describe("the iOS copy", () => {
  // iOS and the island draw from a copy of these numbers (apps/ios/Dray/BotFace.swift).
  const swift = readFileSync(new URL("../../../ios/Dray/BotFace.swift", import.meta.url), "utf8");

  it("holds every shape and eye as they are here", () => {
    for (const shape of SHAPES) {
      expect(swift).toContain(`"${shape}": "${SHAPE_PATHS[shape]}"`);
      const { width, height, gap, centre } = EYES[shape];
      expect(swift).toContain(`"${shape}": Eye(width: ${width}, height: ${height}, gap: ${gap}, centre: ${centre})`);
    }
  });
});

describe("the site's copy", () => {
  // drayhq.com draws the same faces from a copy (apps/web/src/components/app), its build reading nothing here.
  const read = (path: string) => readFileSync(new URL(path, import.meta.url), "utf8");
  const body = (source: string) => source.slice(source.indexOf("/// Every shape a face can take"));

  it("draws the same shapes and eyes", () => {
    expect(read("../../../web/src/components/app/botShapes.ts")).toBe(read("./botShapes.ts"));
  });

  it("picks the same colours and seeds the same faces", () => {
    expect(body(read("../../../web/src/components/app/botAvatar.ts"))).toBe(body(read("./botAvatar.ts")));
  });
});

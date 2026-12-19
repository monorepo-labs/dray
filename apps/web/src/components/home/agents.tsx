import type { ReactNode } from "react";
import { AntigravityGlyph } from "@/components/AntigravityGlyph";
import { ClaudeGlyph } from "@/components/ClaudeGlyph";
import { FxGlyph } from "@/components/FxGlyph";
import { GrokGlyph } from "@/components/GrokGlyph";
import { OpenAIGlyph } from "@/components/OpenAIGlyph";
import { OmpGlyph } from "@/components/OmpGlyph";
import { OpenCodeGlyph } from "@/components/OpenCodeGlyph";
import { PiGlyph } from "@/components/PiGlyph";

// Its own module, not Subscriptions': that one is a client module, and a
// server component importing from it gets a client reference, not the array.
export const AGENTS: [string, ReactNode][] = [
  ["Claude Code", <ClaudeGlyph key="claude" className="size-10" />],
  ["Codex", <OpenAIGlyph key="codex" className="size-10 opacity-80" />],
  ["pi", <PiGlyph key="pi" className="size-10" />],
  ["omp", <OmpGlyph key="omp" className="h-9 w-10" />],
  ["OpenCode", <OpenCodeGlyph key="opencode" className="size-10 opacity-80" />],
  ["Grok", <GrokGlyph key="grok" className="size-10 opacity-80" />],
  ["fx", <FxGlyph key="fx" className="size-10 opacity-80" />],
  ["Antigravity", <AntigravityGlyph key="antigravity" className="size-10" />],
];

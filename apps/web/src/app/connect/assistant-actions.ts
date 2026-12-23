"use server";

import { APIError } from "better-auth/api";
import { headers } from "next/headers";
import { notFound } from "next/navigation";

import { answerCode, answerQuery, type Picked } from "@/lib/assistants";
import { MCP_ORIGIN } from "@/lib/mcp-oauth";

/// `expired` covers a sign-in already answered too.
type Refused = { error: "expired" | "signed_out" };

/// Answers an assistant's browser sign-in, and says where to send the browser.
export async function answerSignIn(
  query: string,
  allow: boolean,
  picked: Picked,
): Promise<{ url: string } | Refused> {
  if (!MCP_ORIGIN) notFound();
  try {
    return { url: await answerQuery(query, allow, picked, await headers()) };
  } catch (e) {
    if (e instanceof APIError) return { error: e.statusCode === 401 ? "signed_out" : "expired" };
    throw e;
  }
}

/// Answers a sign-in by link and code. There is nowhere to send the browser:
/// the agent is asking on its own.
export async function answerDevice(code: string, allow: boolean, picked: Picked): Promise<Refused | null> {
  if (!MCP_ORIGIN) notFound();
  return (await answerCode(code, allow, picked, await headers())) ? null : { error: "expired" };
}

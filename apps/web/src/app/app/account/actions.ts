"use server";

import { revalidatePath } from "next/cache";
import { headers } from "next/headers";

import { auth, isTaken } from "@/lib/auth";
import { pool } from "@/lib/db";
import { usernameProblem } from "@/lib/slug";

/// Saves the reader's name and username. Email stays as Google gave it.
export async function saveAccount(input: { name: string; username: string }): Promise<string | null> {
  const session = await auth.api.getSession({ headers: await headers() });
  if (!session) return "Sign in again.";
  const name = input.name.trim();
  const username = input.username.trim().toLowerCase();
  if (!name) return "Your name can't be empty.";
  if (name.length > 80) return "Keep your name under 80 characters.";
  const problem = usernameProblem(username);
  if (problem) return problem;
  try {
    await pool.query(`update "user" set name = $1, username = $2, "updatedAt" = now() where id = $3`, [
      name,
      username,
      session.user.id,
    ]);
  } catch (e) {
    if (isTaken(e)) return `@${username} is taken.`;
    throw e;
  }
  revalidatePath("/app", "layout");
  return null;
}

/// Signs one app out: its credential goes, and its next check with the site
/// gets a 401 and brings back its sign-in.
export async function signOutDevice(id: string): Promise<string | null> {
  const session = await auth.api.getSession({ headers: await headers() });
  if (!session) return "Sign in again.";
  await pool.query(`delete from app_session where id = $1 and "userId" = $2`, [id, session.user.id]);
  revalidatePath("/app/account");
  return null;
}

/// Signs every app out, and every browser but this one.
export async function signOutEverywhere(): Promise<string | null> {
  const h = await headers();
  const session = await auth.api.getSession({ headers: h });
  if (!session) return "Sign in again.";
  await pool.query(`delete from app_session where "userId" = $1`, [session.user.id]);
  await auth.api.revokeOtherSessions({ headers: h });
  revalidatePath("/app/account");
  return null;
}

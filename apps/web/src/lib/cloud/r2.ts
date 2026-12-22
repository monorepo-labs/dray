import { createHash, createHmac } from "node:crypto";

/// Cloud task archives in R2, reached by presigned S3 URLs so a machine
/// uploads and downloads straight to the bucket and the archive never passes
/// through a function's body limit. SigV4 by hand: four lines of HMAC beat a
/// dependency. Plain Node, so tests load it as is.

export type R2 = { accountId: string; accessKeyId: string; secretAccessKey: string; bucket: string; endpoint?: string };

/// R2 from `R2_ACCOUNT_ID`, `R2_ACCESS_KEY_ID`, `R2_SECRET_ACCESS_KEY` and
/// `R2_BUCKET`, or null while any is unset. `R2_ENDPOINT` points a test at
/// a local S3.
export function r2FromEnv(): R2 | null {
  const { R2_ACCOUNT_ID, R2_ACCESS_KEY_ID, R2_SECRET_ACCESS_KEY, R2_BUCKET, R2_ENDPOINT } = process.env;
  if (!R2_ACCOUNT_ID || !R2_ACCESS_KEY_ID || !R2_SECRET_ACCESS_KEY || !R2_BUCKET) return null;
  return {
    accountId: R2_ACCOUNT_ID,
    accessKeyId: R2_ACCESS_KEY_ID,
    secretAccessKey: R2_SECRET_ACCESS_KEY,
    bucket: R2_BUCKET,
    endpoint: R2_ENDPOINT || undefined,
  };
}

const hmac = (key: Buffer | string, data: string) => createHmac("sha256", key).update(data).digest();
const sha256 = (data: string) => createHash("sha256").update(data).digest("hex");
/// RFC 3986, which S3 signs: `encodeURIComponent` leaves `!'()*` bare.
const enc = (s: string) => encodeURIComponent(s).replace(/[!'()*]/g, (c) => `%${c.charCodeAt(0).toString(16).toUpperCase()}`);

/// A URL that lets whoever holds it `method` the object at `key` for
/// `seconds`, and nothing else.
export function presign(r2: R2, method: "GET" | "PUT" | "DELETE", key: string, seconds = 3600, now = new Date()): string {
  const base = new URL(r2.endpoint ?? `https://${r2.accountId}.r2.cloudflarestorage.com`);
  const path = `/${enc(r2.bucket)}/${key.split("/").map(enc).join("/")}`;
  const stamp = now.toISOString().replace(/[-:]/g, "").replace(/\.\d{3}/, "");
  const day = stamp.slice(0, 8);
  const scope = `${day}/auto/s3/aws4_request`;
  const query = [
    ["X-Amz-Algorithm", "AWS4-HMAC-SHA256"],
    ["X-Amz-Credential", `${r2.accessKeyId}/${scope}`],
    ["X-Amz-Date", stamp],
    ["X-Amz-Expires", String(seconds)],
    ["X-Amz-SignedHeaders", "host"],
  ]
    .map(([k, v]) => `${enc(k)}=${enc(v)}`)
    .sort()
    .join("&");
  const canonical = [method, path, query, `host:${base.host}`, "", "host", "UNSIGNED-PAYLOAD"].join("\n");
  const toSign = ["AWS4-HMAC-SHA256", stamp, scope, sha256(canonical)].join("\n");
  const signingKey = ["auto", "s3", "aws4_request"].reduce((k, part) => hmac(k, part), hmac(`AWS4${r2.secretAccessKey}`, day));
  const signature = createHmac("sha256", signingKey).update(toSign).digest("hex");
  return `${base.origin}${path}?${query}&X-Amz-Signature=${signature}`;
}

/// Deletes one object. One already gone answers the same.
export async function remove(r2: R2, key: string): Promise<void> {
  const res = await fetch(presign(r2, "DELETE", key, 300), { method: "DELETE", signal: AbortSignal.timeout(20_000) });
  if (!res.ok && res.status !== 404) throw new Error(`R2 delete ${key}: ${res.status}`);
}

/// Where one task's archive lives: one object per session per machine.
export const archiveKey = (machine: string, session: string) => `cloud-archives/${machine}/${session}.tar.gz`;

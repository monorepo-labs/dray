import { notFound } from "next/navigation";
import { COMPETITORS, competitor } from "@/lib/vs";
import { OG_SIZE, vsImage } from "@/lib/vs-og";

export const size = OG_SIZE;
export const contentType = "image/png";
// Built with the pages, so the logo files are read at build and never at request time.
export const dynamicParams = false;

export function generateStaticParams() {
  return COMPETITORS.map((c) => ({ slug: c.slug }));
}

export const alt = "Dray compared with another app for coding agents";

export default async function Image({ params }: { params: Promise<{ slug: string }> }) {
  const other = competitor((await params).slug);
  if (!other) notFound();
  return vsImage(other);
}

export type Theme = "light" | "dark";

const KEY = "acme.theme";

export function readTheme(): Theme | null {
  const saved = localStorage.getItem(KEY);
  return saved === "light" || saved === "dark" ? saved : null;
}

export function writeTheme(theme: Theme) {
  localStorage.setItem(KEY, theme);
}

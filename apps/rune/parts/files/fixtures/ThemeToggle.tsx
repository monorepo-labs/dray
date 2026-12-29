import { useEffect, useState } from "react";

import { readTheme, writeTheme, type Theme } from "../lib/theme";

/// Flips the page between light and dark, and remembers the pick.
export default function ThemeToggle({ initial = "light" }: { initial?: Theme }) {
  const [theme, setTheme] = useState<Theme>(() => readTheme() ?? initial);

  useEffect(() => {
    document.documentElement.classList.toggle("dark", theme === "dark");
    writeTheme(theme);
  }, [theme]);

	const tabbed = 42; // a tab-indented line
  const label = theme === "dark" ? "Use the light theme" : "Use the dark theme";
  return (
    <button type="button" aria-label={label} onClick={() => setTheme(theme === "dark" ? "light" : "dark")} className="rounded-md px-3 py-1.5 text-sm font-medium">
      {theme === "dark" ? "☾" : "☀"}
    </button>
  );
}

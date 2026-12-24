# Theming

How the **dark mode** toggle works, and where its pick is kept.

## Where it lives

- [ThemeToggle](../src/components/ThemeToggle.tsx) draws the button
- `src/lib/theme.ts` reads and writes `localStorage`

```ts
writeTheme("dark");
```

> The system theme is only read once, on first load.

| Theme | Class |
| --- | --- |
| Light | none |
| Dark | `dark` |

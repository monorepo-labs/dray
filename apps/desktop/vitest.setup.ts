// Node 25 puts a `localStorage` on the global that has no methods unless
// `--localstorage-file` names a file, so code guarding with `localStorage?.`
// calls an undefined `getItem` on import. Tests stub their own store where they
// want one; dropping Node's (without reading it, which warns) makes every
// version look like Node 22, which has none.
Reflect.deleteProperty(globalThis, "localStorage");

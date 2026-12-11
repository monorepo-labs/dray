/// Fix on a base's failed app (#2015): what the task it starts is told.

/// An app whose build failed in a base, with where the base lives.
export type BaseFix = {
  repo: string;
  app: { name: string; path: string; build: string };
  error: string;
  /// The server kept the build's whole output, which `dray sandbox base log` prints.
  log?: boolean;
  /// The machine holding the base, as `dray machine ls` names it; null for
  /// the one the task runs on.
  machine: string | null;
};

/// The task's brief: the app, its build and the error, and how to mend the
/// base with `dray sandbox` rather than leave a note for the reader.
export function baseFixPrompt(fix: BaseFix): string {
  const sandbox = fix.machine ? `dray sandbox --machine ${JSON.stringify(fix.machine)}` : "dray sandbox";
  const { name, path, build } = fix.app;
  return [
    `${name} (${path === "." ? "the repo's root" : path}) failed to build in the Boat sandbox base for ${fix.repo}.`,
    "",
    `Its build command: \`${build}\``,
    "",
    "The error from the base build:",
    "```",
    fix.error.trim(),
    "```",
    "",
    ...(fix.log ? [`Those are the lines naming the error. The build's whole output: \`${sandbox} base log ${fix.repo} --app ${path}\``, ""] : []),
    `Work out what the base is missing, a system package, a setup step or a wrong command, and fix the base's setup with \`${sandbox} base set ${fix.repo} …\`; \`${sandbox} base show ${fix.repo}\` shows it. A system package goes in --install, before the project's own install. Then rebuild with \`${sandbox} base build ${fix.repo} --no-wait\` and follow it with \`${sandbox} base wait ${fix.repo} --max-minutes 1\` until it ends, again until ${name} builds. Change the project's own code only where the build itself is broken, and say so.`,
  ].join("\n");
}

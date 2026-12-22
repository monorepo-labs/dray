/// The choices Yogesh may still change (#1899), each in this one place.
export type Policy = {
  /// Whether a mention that found its machine asleep starts by itself once
  /// the machine is back, or waits for a press on Start. Either way its words
  /// are read back from Slack, not kept here.
  startsByItself: boolean;
  /// Whether somebody with this role in the org that added Dray may set a
  /// channel's and the workspace's defaults. Anyone may set their own.
  setsDefaults: (role: string) => boolean;
};

export const POLICY: Policy = {
  startsByItself: false,
  setsDefaults: (role) => role.split(",").some((r) => r === "owner" || r === "admin"),
};

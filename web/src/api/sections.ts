import type { ArenaSettings, Controls, Display, GameCommand, GameSnapshot, Loadout, Network, ParamValue, RangeSettings, Rules, Settings, Stage } from "./types";

/** Une partie de l'état du jeu que l'interface change : où la lire, où l'écrire, comment la demander. */
export interface Section<T> {
  key: string;
  read(snapshot: GameSnapshot): T;
  write(snapshot: GameSnapshot, value: T): GameSnapshot;
  command(value: T): GameCommand;
}

function setting<K extends keyof Settings>(key: K, command: (value: Settings[K]) => GameCommand): Section<Settings[K]> {
  return {
    key,
    read: (snapshot) => snapshot.settings[key],
    write: (snapshot, value) => ({ ...snapshot, settings: { ...snapshot.settings, [key]: value } }),
    command,
  };
}

export const sections = {
  stage: setting("stage", (value: Stage) => ({ do: "setStage", with: value })),
  range: setting("range", (value: RangeSettings) => ({ do: "setRange", with: value })),
  arena: setting("arena", (value: ArenaSettings) => ({ do: "setArena", with: value })),
  loadout: setting("loadout", (value: Loadout) => ({ do: "setLoadout", with: value })),
  rules: setting("rules", (value: Rules) => ({ do: "setRules", with: value })),
  controls: setting("controls", (value: Controls) => ({ do: "setControls", with: value })),
  display: setting("display", (value: Display) => ({ do: "setDisplay", with: value })),
  network: setting("network", (value: Network) => ({ do: "setNetwork", with: value })),
  recording: setting("recording", (value: boolean) => ({ do: "setRecording", with: value })),
};

export const armed: Section<boolean> = {
  key: "armed",
  read: (snapshot) => snapshot.bot?.armed ?? false,
  write: (snapshot, value) => (snapshot.bot ? { ...snapshot, bot: { ...snapshot.bot, armed: value } } : snapshot),
  command: (value) => ({ do: "arm", with: value }),
};

export function botParam(id: string): Section<ParamValue | undefined> {
  return {
    key: `param:${id}`,
    read: (snapshot) => snapshot.bot?.values[id],
    write: (snapshot, value) =>
      snapshot.bot && value !== undefined ? { ...snapshot, bot: { ...snapshot.bot, values: { ...snapshot.bot.values, [id]: value } } } : snapshot,
    command: (value) => ({ do: "setBotParam", with: { id, value: value ?? false } }),
  };
}

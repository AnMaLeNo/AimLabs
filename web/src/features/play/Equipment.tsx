import { useLab, useSection } from "../../api/hooks";
import { sections } from "../../api/sections";
import type { AgentInfo, WeaponInfo } from "../../api/types";
import { plain } from "../../domain/format";
import { Picker, type PickerGroup } from "../../ui/Picker";

export function agentGroups(agents: readonly AgentInfo[]): PickerGroup[] {
  return [{ items: agents.map(({ slug, name }) => ({ value: slug, label: name })) }];
}

export function weaponGroups(weapons: readonly WeaponInfo[]): PickerGroup[] {
  const group = (name: string, automatic: boolean) => ({
    name,
    items: weapons
      .filter((weapon) => weapon.automatic === automatic)
      .map(({ slug, name: label, shotsPerSecond }) => ({ value: slug, label, detail: `${plain(shotsPerSecond, 1)}/s` })),
  });
  return [group("Automatiques : elles tirent tant que le bouton est tenu", true), group("Coup par coup", false)];
}

/** Ce que le joueur a en main. */
export function Equipment() {
  const lab = useLab().data;
  const { value: loadout, set } = useSection(sections.loadout);
  if (!lab || !loadout) return null;
  return (
    <div className="grid grid-cols-2 gap-2">
      <Picker label="Arme en main" value={loadout.weapon} groups={weaponGroups(lab.weapons)} columns={3} onChange={(weapon) => set({ ...loadout, weapon })} />
      <Picker label="Bras de" value={loadout.agent} groups={agentGroups(lab.agents)} columns={5} onChange={(agent) => set({ ...loadout, agent })} />
    </div>
  );
}

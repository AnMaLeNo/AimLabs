import { useLab, useSection } from "../../api/hooks";
import { sections } from "../../api/sections";
import type { AgentInfo, WeaponInfo } from "../../api/types";
import { metres, plain } from "../../domain/format";
import { Picker, type PickerGroup } from "../../ui/Picker";

export function agentGroups(agents: readonly AgentInfo[]): PickerGroup[] {
  return [{ items: agents.map(({ slug, name }) => ({ value: slug, label: name })) }];
}

/** Les armes à feu, les seules qu'une épreuve accepte : une lame n'atteint aucune de ses cibles. */
export const firearms = (weapons: readonly WeaponInfo[]) => weapons.filter(({ reach }) => reach === null);

export function weaponGroups(weapons: readonly WeaponInfo[]): PickerGroup[] {
  const group = (name: string, of: (weapon: WeaponInfo) => boolean) => ({
    name,
    items: weapons.filter(of).map(({ slug, name: label, shotsPerSecond, reach }) => ({ value: slug, label, detail: reach === null ? `${plain(shotsPerSecond, 1)}/s` : metres(reach) })),
  });
  return [
    group("Automatiques : elles tirent tant que le bouton est tenu", ({ automatic, reach }) => automatic && reach === null),
    group("Coup par coup", ({ automatic, reach }) => !automatic && reach === null),
    group("Au contact : jusqu’où elle touche", ({ reach }) => reach !== null),
  ].filter(({ items }) => items.length > 0);
}

/** Ce que le joueur a en main. */
export function Equipment() {
  const lab = useLab();
  const { value: loadout, set } = useSection(sections.loadout);
  if (!lab || !loadout) return null;
  return (
    <div className="grid grid-cols-2 gap-2">
      <Picker label="Arme en main" value={loadout.weapon} groups={weaponGroups(lab.weapons)} columns={3} onChange={(weapon) => set({ ...loadout, weapon })} />
      <Picker label="Bras de" value={loadout.agent} groups={agentGroups(lab.agents)} columns={5} onChange={(agent) => set({ ...loadout, agent })} />
    </div>
  );
}

import { useState } from "react";

import { useBenchRunning, useLab, useSection } from "../../api/hooks";
import { sections } from "../../api/sections";
import { metres } from "../../domain/format";
import { type Frame, LAID_ONLY, placeInRow, SHOWCASE, showcaseExtent, toPixel, weaponPlaces } from "../../domain/plan";
import { Ground } from "./Ground";

/** La vitrine vue de dessus : qui est où dans la rangée, et les armes au sol, que l'on prend d'un clic. */
export function ShowcasePlan() {
  const lab = useLab();
  const { value: loadout, set } = useSection(sections.loadout);
  const taken = useBenchRunning();
  const [pointed, setPointed] = useState<string | null>(null);
  if (!lab || !loadout) return null;
  const { agents, weapons } = lab;
  const places = weaponPlaces(weapons.map(({ slug }) => slug));
  const laid = (frame: Frame, slug: string) => toPixel(frame, { x: places.get(slug) ?? 0, ahead: SHOWCASE.weapons.ahead });
  return (
    <Ground
      label="La vitrine, vue de dessus"
      extent={showcaseExtent(agents.length)}
      overlay={<p className="absolute inset-x-0 bottom-1 pr-3 text-right text-xs text-ink-2">{pointed ?? "Clique sur une arme pour la prendre"}</p>}
    >
      {(frame) => (
        <>
          <g aria-hidden="true" className="narrow fill-ink-2 text-xs">
            {agents.map((agent, index) => {
              const x = placeInRow(index, agents.length, SHOWCASE.agents.spacing);
              const { left, top } = toPixel(frame, { x, ahead: SHOWCASE.agents.ahead });
              const name = `${agent.name}, ${x === 0 ? "en face" : `${metres(Math.abs(x))} à ${x < 0 ? "gauche" : "droite"}`}`;
              return (
                <g key={agent.slug} onPointerEnter={() => setPointed(name)} onPointerLeave={() => setPointed(null)} className={agent.slug === loadout.agent ? "fill-ink" : undefined}>
                  <rect x={left - (SHOWCASE.agents.spacing * frame.scale) / 2} y={top - 84} width={SHOWCASE.agents.spacing * frame.scale} height="92" fill="transparent" />
                  <circle cx={left} cy={top} r={Math.max(3, 0.25 * frame.scale)} fill="currentColor" className={agent.slug === loadout.agent ? "text-ink" : "text-ink-3"} />
                  <text transform={`translate(${left} ${top - 9}) rotate(-90)`} dominantBaseline="central">
                    {agent.name}
                  </text>
                </g>
              );
            })}
          </g>
          {Object.entries(LAID_ONLY).map(([slug, name]) => {
            const { left, top } = laid(frame, slug);
            return <circle key={slug} cx={left} cy={top} r="2" className="fill-ink-3" onPointerEnter={() => setPointed(`${name}, qui ne se prend pas`)} onPointerLeave={() => setPointed(null)} />;
          })}
          {weapons.map((weapon) => {
            const { left, top } = laid(frame, weapon.slug);
            const equipped = weapon.slug === loadout.weapon;
            const wide = SHOWCASE.weapons.spacing * frame.scale;
            return (
              <g
                key={weapon.slug}
                role="button"
                tabIndex={taken ? -1 : 0}
                aria-disabled={taken}
                aria-label={`Prendre l’arme ${weapon.name}`}
                aria-pressed={equipped}
                className="group/weapon cursor-pointer outline-none aria-disabled:pointer-events-none"
                onPointerEnter={() => setPointed(weapon.name)}
                onPointerLeave={() => setPointed(null)}
                onFocus={() => setPointed(weapon.name)}
                onBlur={() => setPointed(null)}
                onClick={() => set({ ...loadout, weapon: weapon.slug })}
                onKeyDown={(event) => {
                  if (event.key !== "Enter" && event.key !== " ") return;
                  event.preventDefault();
                  set({ ...loadout, weapon: weapon.slug });
                }}
              >
                <rect x={left - wide / 2} y={top - 16} width={wide} height="32" fill="transparent" />
                <path
                  d={`M${left} ${top - 8}v16`}
                  strokeWidth={equipped ? 4 : 2.5}
                  className={`${equipped ? "stroke-ink" : "stroke-ink-3"} group-hover/weapon:stroke-ink group-focus-visible/weapon:stroke-focus`}
                />
                {equipped && (
                  <text x={left} y={top + 21} textAnchor="middle" className="narrow fill-ink text-xs">
                    {weapon.name}
                  </text>
                )}
              </g>
            );
          })}
        </>
      )}
    </Ground>
  );
}

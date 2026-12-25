import { useState } from "react";

import { useSection } from "../../api/hooks";
import { sections } from "../../api/sections";
import { linear, ticks } from "../../charts/scale";
import { fixed, plain, withUnit } from "../../domain/format";
import { cmPerTurn, sensitivityFor } from "../../domain/mouse";
import { Notice } from "../../ui/Notice";
import { NumberField } from "../../ui/NumberField";
import { Drawing, useSize } from "../../ui/Drawing";

const STORED = "aimlabs.dpi";

/** La résolution de la souris ne regarde que cette page : elle sert à dire la sensibilité en centimètres. */
function useDpi(): [number, (dpi: number) => void] {
  const [dpi, setDpi] = useState(() => Number(localStorage.getItem(STORED)) || 800);
  return [
    dpi,
    (next) => {
      localStorage.setItem(STORED, String(next));
      setDpi(next);
    },
  ];
}

export function MouseSection() {
  const { value: controls, set, refusal } = useSection(sections.controls);
  const [dpi, setDpi] = useDpi();
  if (!controls) return null;
  const { sensitivity } = controls;
  const turn = cmPerTurn(sensitivity, dpi);
  return (
    <section aria-labelledby="mouse">
      <h2 id="mouse" className="text-lg">
        Souris
      </h2>
      <p className="text-sm text-ink-2">La même échelle que dans Valorant : reprends ta valeur telle quelle.</p>
      <div className="mt-3 grid grid-cols-3 gap-2.5 max-sm:grid-cols-2">
        <NumberField label="Sensibilité" value={sensitivity} min={0.01} max={10} step={0.01} precision={0.001} onChange={(next) => set({ ...controls, sensitivity: next })} />
        <NumberField label="DPI de ta souris" value={dpi} min={100} max={32_000} step={50} onChange={setDpi} />
        <NumberField label="Pour un tour complet" value={Number(turn.toFixed(1))} min={1} max={1000} step={0.5} precision={0.1} unit="cm" onChange={(cm) => set({ ...controls, sensitivity: Number(sensitivityFor(cm, dpi).toFixed(3)) })} />
      </div>
      <TurnRuler cm={turn} />
      {refusal && <Notice error className="mt-2">{refusal}</Notice>}
    </section>
  );
}

/** Ce qu'il faut pousser la souris pour un tour et pour un demi-tour, sur une règle graduée en centimètres. */
function TurnRuler({ cm }: { cm: number }) {
  const [ref, { width }] = useSize<HTMLDivElement>();
  const top = [30, 60, 90, 150, 300, 600, 1000].find((candidate) => candidate >= cm) ?? 1000;
  const x = linear([0, top], [1, Math.max(2, width - 30)]);
  return (
    <div ref={ref} className="mt-4">
      {width > 0 && (
        <Drawing width={width} height={54} role="img" aria-label={`${withUnit(fixed(cm, 1), "cm")} pour un tour, ${withUnit(fixed(cm / 2, 1), "cm")} pour se retourner`} className="tabular text-xs">
          <rect x={x(0)} y="17" width={x(cm) - x(0)} height="9" fill="var(--color-transport)" fillOpacity="0.55" />
          <rect x={x(0)} y="17" width={x(cm / 2) - x(0)} height="9" fill="var(--color-transport)" />
          <text x={x(cm / 2)} y="11" textAnchor="end" className="fill-ink-2">
            se retourner
          </text>
          <text x={x(cm)} y="11" textAnchor={x(cm) > 170 ? "end" : "start"} className="fill-ink-2">
            un tour
          </text>
          <path d={`M${x(0)} 31.5H${x(top)}`} stroke="var(--color-line-strong)" />
          {ticks(0, top, 6).map((mark) => (
            <g key={mark}>
              <path d={`M${x(mark)} 31v5`} stroke="var(--color-line-strong)" />
              <text x={x(mark)} y="49" textAnchor={mark === 0 ? "start" : "middle"} className="fill-ink-3">
                {mark === top ? withUnit(plain(mark), "cm") : plain(mark)}
              </text>
            </g>
          ))}
        </Drawing>
      )}
    </div>
  );
}

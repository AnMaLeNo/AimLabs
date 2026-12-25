import { type ReactNode, useId } from "react";

import { useBenchRunning, useCommand, useLive, useSection } from "../../api/hooks";
import { botParam } from "../../api/sections";
import type { ParamSpec, ParamValue } from "../../api/types";
import { plain, withUnit } from "../../domain/format";
import { keyName } from "../../domain/keys";
import { Button } from "../../ui/Button";
import { cx } from "../../ui/classes";
import { Frozen } from "../../ui/Frozen";
import { Icon } from "../../ui/icons";
import { Kbd } from "../../ui/Kbd";
import { useLayout } from "../../ui/layout";
import { Notice } from "../../ui/Notice";
import { NumberField } from "../../ui/NumberField";
import { Picker } from "../../ui/Picker";
import { Segmented } from "../../ui/Segmented";
import { Slider } from "../../ui/Slider";
import { SwitchTrack } from "../../ui/Switch";

/** Les paramètres que le bot a déclarés. Chaque changement lui parvient tout de suite, pendant qu'il tourne. */
export function Params() {
  const params = useLive(({ snapshot }) => snapshot?.bot?.params ?? null);
  const changed = useLive(({ snapshot }) => snapshot?.bot?.params.some(({ id, default: origin }) => snapshot.bot?.values[id] !== origin) ?? false);
  const command = useCommand();
  const taken = useBenchRunning();
  if (!params) return null;
  if (params.length === 0) return <p className="px-3 text-sm text-ink-2">Ce bot ne déclare aucun paramètre. Ajoute-lui des interrupteurs, des curseurs ou des choix dans son code : ils apparaîtront ici.</p>;
  return (
    <div className="min-h-0 flex-1 overflow-y-auto px-3 pb-3">
      {taken && <p className="pb-2 text-sm text-ink-2">Ils ne bougent pas pendant une épreuve : son résultat les garde.</p>}
      <Frozen when={taken}>
        <ul className="divide-y divide-line">
          {params.map((spec) => (
            <li key={spec.id} className="py-2 first:pt-0">
              <Param spec={spec} />
            </li>
          ))}
        </ul>
        {changed && (
          <Button look="quiet" small icon="restart" className="mt-1 -ml-2" onClick={() => command.mutate({ do: "resetBotParams" })}>
            Tout remettre aux valeurs d’origine
          </Button>
        )}
      </Frozen>
    </div>
  );
}

function Param({ spec }: { spec: ParamSpec }) {
  const { value, set, refusal } = useSection(botParam(spec.id));
  const current = value ?? spec.default;
  return (
    <>
      <Control spec={spec} value={current} onChange={set} />
      {refusal && <Notice error className="mt-1">{refusal}</Notice>}
    </>
  );
}

function Control({ spec, value, onChange }: { spec: ParamSpec; value: ParamValue; onChange(value: ParamValue): void }) {
  const id = useId();
  const layout = useLayout();
  const { kind, label, help } = spec;
  const key = spec.key && <Kbd className="text-ink-2">{keyName(spec.key, layout)}</Kbd>;
  const restore = value !== spec.default && (
    <button type="button" aria-label={`${label} : revenir à ${valueText(spec, spec.default)}`} onClick={() => onChange(spec.default)} className="text-ink-3 hover:text-ink">
      <Icon name="restart" />
    </button>
  );

  switch (kind.type) {
    case "toggle":
      return (
        <Row label={label} labelFor={id} help={help} marks={<>{key}</>} restore={restore} short>
          <div className="flex justify-end">
            <SwitchTrack id={id} checked={value === true} onChange={onChange} />
          </div>
        </Row>
      );
    case "slider": {
      const number = Number(value);
      return (
        <Row label={label} labelFor={id} help={help} marks={<>{key}</>} restore={restore}>
          <div className="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-2.5">
            <Slider id={id} value={number} min={kind.min} max={kind.max} step={kind.step} origin={Number(spec.default)} text={valueText(spec, value)} onChange={onChange} />
            <div className="w-[6.4rem] max-sm:w-[9rem]">
              <NumberField hideLabel label={label} value={number} min={kind.min} max={kind.max} step={kind.step} unit={kind.unit} onChange={onChange} />
            </div>
          </div>
        </Row>
      );
    }
    case "choice":
      return (
        <Row label={label} help={help} marks={<>{key}</>} restore={restore}>
          {kind.options.length <= 4 ? (
            <Segmented label={label} value={String(value)} options={kind.options} onChange={onChange} fill />
          ) : (
            <Picker hideLabel label={label} value={String(value)} groups={[{ items: kind.options }]} columns={3} onChange={onChange} />
          )}
        </Row>
      );
  }
}

interface RowProps {
  label: string;
  labelFor?: string;
  help: string;
  marks: ReactNode;
  restore: ReactNode;
  /** La commande est petite : même sur un téléphone, elle reste à côté du nom. */
  short?: boolean;
  children: ReactNode;
}

/** Le nom à gauche, la commande à droite, l'explication dessous : les lignes se lisent en colonne. */
function Row({ label, labelFor, help, marks, restore, short = false, children }: RowProps) {
  const Name = labelFor ? "label" : "span";
  return (
    <div>
      <div className={cx("grid items-center gap-3", short ? "grid-cols-[minmax(0,1fr)_auto]" : "grid-cols-[minmax(0,0.8fr)_minmax(0,1fr)] max-sm:grid-cols-1 max-sm:gap-1")}>
        <div className="flex min-w-0 items-center gap-2">
          <Name {...(labelFor ? { htmlFor: labelFor } : {})} className="min-w-0 font-[540] text-balance">
            {label}
          </Name>
          {marks}
          {restore}
        </div>
        {children}
      </div>
      {help && <p className="mt-0.5 text-sm text-ink-3">{help}</p>}
    </div>
  );
}

export function valueText({ kind }: ParamSpec, value: ParamValue): string {
  switch (kind.type) {
    case "toggle":
      return value === true ? "oui" : "non";
    case "slider":
      return withUnit(plain(Number(value)), kind.unit);
    case "choice":
      return kind.options.find((option) => option.value === value)?.label ?? String(value);
  }
}

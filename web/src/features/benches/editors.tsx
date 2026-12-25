import { type ReactNode, useId } from "react";

import { useLab } from "../../api/hooks";
import type { AimHeight, CrossingSpeeds } from "../../api/types";
import { CASE_TEXTS, CASES, type Config, DEFAULTS, HEIGHT_NAMES, HEIGHTS, SUCCESS_TEXTS } from "../../domain/bench";
import { plain, withUnit } from "../../domain/format";
import { toggled } from "../../domain/stats";
import { Button } from "../../ui/Button";
import { cx } from "../../ui/classes";
import { Drawing, rem } from "../../ui/Drawing";
import { HEIGHT_CM, Mannequin } from "../../ui/Mannequin";
import { NumberField } from "../../ui/NumberField";
import { Picker } from "../../ui/Picker";
import { Segmented, Toggles } from "../../ui/Segmented";
import { agentGroups, firearms, weaponGroups } from "../play/Equipment";

interface EditorProps<B> {
  bench: B;
  onChange(bench: B): void;
}

/** Une question, sa réponse, et ce qu'elle change. */
function Question({ title, help, children }: { title: string; help?: ReactNode; children: ReactNode }) {
  const id = useId();
  return (
    <fieldset aria-describedby={help ? id : undefined} className="min-w-0">
      <legend className="mb-1.5 font-[580]">{title}</legend>
      {children}
      {help && (
        <p id={id} className="mt-1.5 max-w-[40rem] text-sm text-ink-3">
          {help}
        </p>
      )}
    </fieldset>
  );
}

const DISTANCES = [5, 8, 10, 15, 20, 25, 30, 40];

/** La plus grande vitesse que le jeu sache jouer, en m/s (`METRES_PER_SECOND` dans `core`). */
const FASTEST = 1000;

/** Une distance choisie ailleurs (un ancien résultat) reste proposée. */
function Distances({ values, onChange }: { values: readonly number[]; onChange(values: number[]): void }) {
  const options = [...new Set([...DISTANCES, ...values])].sort((a, b) => a - b);
  return <Toggles label="Distances" values={values} options={options.map((value) => ({ value, label: withUnit(plain(value), "m") }))} onToggle={(value) => onChange(toggled(values, value))} />;
}

function Actors({ target, weapon, seed, onChange }: { target: string; weapon?: string; seed?: number; onChange(change: { target?: string; weapon?: string; seed?: number }): void }) {
  const lab = useLab();
  return (
    <div className="grid max-w-[34rem] grid-cols-3 gap-2.5 max-sm:grid-cols-2">
      <Picker label="Cible" value={target} groups={agentGroups(lab?.agents ?? [])} columns={5} onChange={(next) => onChange({ target: next })} />
      {weapon !== undefined && <Picker label="Arme" value={weapon} groups={weaponGroups(firearms(lab?.weapons ?? []))} columns={3} onChange={(next) => onChange({ weapon: next })} />}
      {seed !== undefined && <NumberField label="Tirage n°" value={seed} min={1} max={9999} step={1} onChange={(next) => onChange({ seed: next })} />}
    </div>
  );
}

const SEED_HELP = "Le même tirage rejoue exactement les mêmes essais : garde-le pour comparer deux bots.";

// ------------------------------------------------------------------------------------------------ traversée

export function CrossingEditor({ bench, onChange }: EditorProps<Config<"crossing">>) {
  const { speeds, success } = bench;
  const setSpeeds = (next: CrossingSpeeds) => onChange({ ...bench, speeds: next });
  return (
    <div className="grid gap-x-10 gap-y-5 md:grid-cols-[minmax(0,42rem)_13.5rem]">
      <div className="min-w-0 space-y-5">
        <Question title="Un passage est réussi quand la cible est…" help={SUCCESS_TEXTS[success].help}>
          <Segmented
            label="Un passage est réussi quand la cible est"
            value={success}
            options={(["seen", "hit", "oneBullet"] as const).map((value) => ({ value, label: value === "oneBullet" ? "Touchée d’une seule balle" : SUCCESS_TEXTS[value].name }))}
            onChange={(next) => onChange({ ...bench, success: next })}
          />
        </Question>
        <Question
          title="À quelle vitesse ?"
          help={
            speeds.kind === "limit"
              ? "L’épreuve cherche la vitesse à laquelle un passage sur deux réussit : chaque passage en essaie une, d’après ce que les précédents ont donné."
              : "Toujours la même vitesse : on compte les réussites. Plus stable que la recherche pour départager deux bots proches."
          }
        >
          <div className="space-y-2.5">
            <Segmented
              label="Vitesse"
              value={speeds.kind}
              options={[
                { value: "limit", label: "Chercher la limite" },
                { value: "fixed", label: "Vitesse fixe" },
              ]}
              onChange={(kind) => setSpeeds(kind === "limit" ? { ...DEFAULTS.crossing.speeds, passes: speeds.passes } : { kind, passes: speeds.passes, speed: 12 })}
            />
            <div className="grid max-w-[29rem] grid-cols-3 gap-2.5 max-sm:grid-cols-2">
              <NumberField label="Passages par distance" value={speeds.passes} min={4} max={200} step={1} onChange={(passes) => setSpeeds({ ...speeds, passes })} />
              {speeds.kind === "fixed" ? (
                <NumberField label="Vitesse" value={speeds.speed} min={0.5} max={FASTEST} step={0.5} unit="m/s" onChange={(speed) => setSpeeds({ ...speeds, speed })} />
              ) : (
                <>
                  <NumberField label="Au plus lent" value={speeds.slowest} min={0.1} max={speeds.fastest} step={0.1} unit="m/s" onChange={(slowest) => setSpeeds({ ...speeds, slowest })} />
                  <NumberField label="Au plus vite" value={speeds.fastest} min={speeds.slowest} max={FASTEST} step={1} unit="m/s" onChange={(fastest) => setSpeeds({ ...speeds, fastest })} />
                </>
              )}
            </div>
          </div>
        </Question>
        <Question title="À quelles distances ?">
          <Distances values={bench.distances} onChange={(distances) => onChange({ ...bench, distances })} />
        </Question>
        <Actors target={bench.target} {...(success === "seen" ? {} : { weapon: bench.weapon })} onChange={(change) => onChange({ ...bench, ...change })} />
      </div>
      <Question title="Le réticule passe sur…">
        <HeightPicker values={bench.heights} onChange={(heights) => onChange({ ...bench, heights })} />
      </Question>
    </div>
  );
}

/** On choisit la hauteur là où elle est, sur le corps. */
function HeightPicker({ values, onChange }: { values: readonly AimHeight[]; onChange(values: AimHeight[]): void }) {
  const SCALE = 1.06;
  const height = 222 * SCALE;
  const top = (value: AimHeight) => (218 - HEIGHT_CM[value]) * SCALE;
  return (
    <div role="group" aria-label="Où passe le réticule sur le corps" className="relative w-[13.2rem]" style={{ height: rem(height) }}>
      <Drawing width={104} height={height} aria-hidden="true" className="absolute inset-y-0 left-0">
        <g transform={`translate(48 ${218 * SCALE}) scale(${SCALE})`} className="text-body">
          <Mannequin />
        </g>
        {HEIGHTS.map((value) => {
          const on = values.includes(value);
          return <path key={value} d={`M0 ${Math.round(top(value)) + 0.5}H104`} stroke={on ? "var(--color-reticle)" : "var(--color-line-strong)"} strokeWidth={on ? 1.5 : 1} strokeDasharray={on ? undefined : "2 4"} />;
        })}
      </Drawing>
      {HEIGHTS.map((value) => {
        const on = values.includes(value);
        return (
          <button
            key={value}
            type="button"
            aria-pressed={on}
            onClick={() => onChange(toggled(values, value))}
            style={{ top: rem(top(value)), left: rem(104) }}
            className={cx(
              "absolute min-w-[6rem] -translate-y-1/2 rounded-sm border px-2.5 py-[0.3rem] text-left text-sm font-[540] max-sm:py-2",
              on ? "border-horizon bg-sky text-ink" : "border-line-strong text-ink-2 hover:bg-press hover:text-ink",
            )}
          >
            {HEIGHT_NAMES[value]}
          </button>
        );
      })}
    </div>
  );
}

// ------------------------------------------------------------------------------------------------ situations

export function SituationsEditor({ bench, onChange }: EditorProps<Config<"situations">>) {
  const every = bench.cases.length === CASES.length;
  return (
    <div className="space-y-5">
      <fieldset>
        <div className="mb-1 flex items-baseline justify-between gap-3">
          <legend className="font-[580]">Quelles situations ?</legend>
          <Button look="quiet" small onClick={() => onChange({ ...bench, cases: every ? [] : [...CASES] })}>
            {every ? "Tout décocher" : "Tout cocher"}
          </Button>
        </div>
        <ul className="grid gap-x-8 border-t border-line md:grid-cols-2">
          {CASES.map((name) => {
            const { name: title, help } = CASE_TEXTS[name];
            const on = bench.cases.includes(name);
            return (
              <li key={name} className="border-b border-line">
                <label className="flex h-full cursor-pointer items-start gap-2.5 py-1.5 hover:bg-press max-sm:py-2.5">
                  <input type="checkbox" checked={on} onChange={() => onChange({ ...bench, cases: toggled(bench.cases, name) })} className="mt-[0.2rem] size-[1.05rem] shrink-0 accent-focus" />
                  <span className="min-w-0">
                    <span className={cx("block font-[540]", !on && "text-ink-2")}>{title}</span>
                    <span className="block text-sm text-ink-3">{help}</span>
                  </span>
                </label>
              </li>
            );
          })}
        </ul>
      </fieldset>
      <div className="w-[9.5rem]">
        <NumberField label="Essais par situation" value={bench.trials} min={1} max={100} step={1} onChange={(trials) => onChange({ ...bench, trials })} />
      </div>
      <div>
        <Actors target={bench.target} weapon={bench.weapon} seed={bench.seed} onChange={(change) => onChange({ ...bench, ...change })} />
        <p className="mt-1.5 text-sm text-ink-3">{SEED_HELP}</p>
      </div>
    </div>
  );
}

// ------------------------------------------------------------------------------------------------ visée

const TRACKING_SPEEDS = [1, 2, 3, 5, 8, 12];

export function AimEditor({ bench, onChange }: EditorProps<Config<"aim">>) {
  const speeds = [...new Set([...TRACKING_SPEEDS, ...bench.trackingSpeeds])].sort((a, b) => a - b);
  return (
    <div className="space-y-5">
      <Question title="Combien d’apparitions à rejoindre ?" help="La cible surgit loin du réticule. On mesure le temps pour y amener la vue, puis pour la toucher.">
        <div className="w-[8.6rem]">
          <NumberField hideLabel label="Apparitions" value={bench.acquisitions} min={0} max={200} step={1} onChange={(acquisitions) => onChange({ ...bench, acquisitions })} />
        </div>
      </Question>
      <Question title="Suivre une cible qui va à…" help="On mesure la part du temps où le réticule reste dessus. Aucune vitesse cochée : pas de suivi.">
        <div className="flex flex-wrap items-end gap-3">
          <Toggles
            label="Vitesses du suivi"
            values={bench.trackingSpeeds}
            options={speeds.map((value) => ({ value, label: withUnit(plain(value), "m/s") }))}
            onToggle={(value) => onChange({ ...bench, trackingSpeeds: toggled(bench.trackingSpeeds, value) })}
          />
          <div className="w-[8.6rem]">
            <NumberField label="Pendant" value={bench.trackingSeconds} min={1} max={60} step={1} unit="s" disabled={bench.trackingSpeeds.length === 0} onChange={(trackingSeconds) => onChange({ ...bench, trackingSeconds })} />
          </div>
        </div>
      </Question>
      <Question title="À quelles distances ?" help="Les apparitions reviennent autant à l’une qu’à l’autre. Le suivi se fait à celle du milieu.">
        <Distances values={bench.distances} onChange={(distances) => onChange({ ...bench, distances })} />
      </Question>
      <div>
        <Actors target={bench.target} weapon={bench.weapon} seed={bench.seed} onChange={(change) => onChange({ ...bench, ...change })} />
        <p className="mt-1.5 text-sm text-ink-3">{SEED_HELP}</p>
      </div>
    </div>
  );
}

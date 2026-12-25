import { useState } from "react";

import type { AimResult } from "../../api/types";
import { Figure } from "../../charts/Figure";
import { ticks } from "../../charts/scale";
import { Sheet, SheetLegend } from "../../charts/Sheet";
import { acquisitionDomain, acquisitionRows, edgeOfSight, lostSentence, sortedTracking, summarizeAim } from "../../domain/aim";
import { fixed, metres, ms, percent, plain, withUnit } from "../../domain/format";
import { ZONE_NAMES } from "../../domain/passes";
import { Meter } from "../../ui/Meter";

export function AimView({ result, sight }: { result: AimResult; sight: number | null }) {
  const both = result.acquisitions.length > 0 && result.tracking.length > 0;
  return (
    <>
      <p className="mb-4 max-w-[62rem] text-sm text-ink-2">
        {both ? "La note est la moyenne de deux parts de temps : celle qu’on retire à une cible qui apparaît, et celle qu’on passe sur une cible qu’on suit." : "La note est la part de temps ci-dessous."}
      </p>
      <div className="grid items-start gap-x-10 gap-y-8 lg:grid-cols-[minmax(0,1.35fr)_minmax(0,1fr)]">
        {result.acquisitions.length > 0 && <Acquisitions result={result} sight={sight} />}
        {result.tracking.length > 0 && <TrackingTable result={result} />}
      </div>
    </>
  );
}

/** Une moitié de la note, avec son titre. */
function Part({ id, title, share }: { id: string; title: string; share: number | null }) {
  return (
    <div className="flex items-baseline justify-between gap-4">
      <h2 id={id} className="text-lg">
        {title}
      </h2>
      {share !== null && <p className="figure tabular text-xl">{percent(share)}</p>}
    </div>
  );
}

function Acquisitions({ result, sight }: { result: AimResult; sight: number | null }) {
  const [story, setStory] = useState<string | null>(null);
  const summary = summarizeAim(result, sight);
  const { reach, hit, denied } = summary;
  const domain = acquisitionDomain([result]);
  const edge = edgeOfSight(result.acquisitions, sight);
  return (
    <section aria-labelledby="acquisitions">
      <Part id="acquisitions" title="Rejoindre la cible" share={denied} />
      <p className="mb-2 text-sm text-ink-2">
        Une cible reste deux secondes si rien ne la touche ; la part est ce qu’on lui en retire.{" "}
        {reach !== null && `Une fois sur deux, le réticule est dessus en moins de ${ms(reach)}${hit === null ? "" : ` et la balle la touche en moins de ${ms(hit)}`}. `}
        {lostSentence(summary, sight)}
      </p>
      <SheetLegend items={["reach", "hit", "head", ...(edge === undefined ? [] : ["limit" as const])]} names={{ limit: "bord de ce que le bot regardait" }} />
      <Figure
        className="mt-3"
        title="Fiche des apparitions"
        note="Une ligne par apparition, de la plus proche du réticule à la plus éloignée."
        readout={story ?? "Pointe une ligne pour lire l’apparition."}
        table={{
          columns: ["Angle", "Distance", "Réticule dessus", "Touchée", "Balles", "Où"],
          rows: result.acquisitions.map(({ angle, distance, reachMs, hitMs, shots, hit: zone }) => [
            `${plain(angle, 0)}°`,
            metres(distance),
            reachMs === null ? "jamais" : ms(reachMs),
            hitMs === null ? "jamais" : ms(hitMs),
            String(shots),
            zone ? ZONE_NAMES[zone] : "",
          ]),
        }}
      >
        <Sheet
          label="Apparitions"
          rows={acquisitionRows(result.acquisitions, sight)}
          limit={edge === undefined ? undefined : { at: edge, low: edge, high: edge }}
          domain={domain}
          marks={ticks(domain[0], domain[1], 6).map((at) => ({ at, text: at === 0 ? "apparaît" : `${plain(at)} ms` }))}
          heads={["où", "touchée à"]}
          labelWidth={72}
          onRead={setStory}
        />
      </Figure>
    </section>
  );
}

function TrackingTable({ result }: { result: AimResult }) {
  return (
    <section aria-labelledby="tracking">
      <Part id="tracking" title="Rester dessus" share={summarizeAim(result, null).onTarget} />
      <p className="mb-2 text-sm text-ink-2">La part du temps où le réticule est sur une cible qui change de sens sans prévenir, et de combien il s’écarte de l’axe du corps.</p>
      <table className="tabular w-full text-sm">
        <thead>
          <tr className="border-b border-line-strong text-left text-ink-2">
            <th scope="col" className="py-1 pr-3 font-[520]">
              Vitesse
            </th>
            <th scope="col" className="py-1 pr-3 font-[520]">
              Distance
            </th>
            <th scope="col" colSpan={2} className="py-1 font-[520]">
              Temps sur elle
            </th>
            <th scope="col" className="py-1 pl-4 text-right font-[520]">
              Écart moyen
            </th>
          </tr>
        </thead>
        <tbody>
          {sortedTracking(result.tracking).map(({ speed, distance, onTarget, meanError }) => (
            <tr key={`${speed}-${distance}`} className="border-b border-line">
              <td className="py-1.5 pr-3 whitespace-nowrap">{withUnit(plain(speed), "m/s")}</td>
              <td className="pr-3 whitespace-nowrap">{metres(distance)}</td>
              <td className="w-full">
                <Meter share={onTarget} onTarget />
              </td>
              <td className="pl-2 text-right font-[600]">{percent(onTarget)}</td>
              <td className="pl-4 text-right whitespace-nowrap">{fixed(meanError, 2)}°</td>
            </tr>
          ))}
        </tbody>
      </table>
    </section>
  );
}

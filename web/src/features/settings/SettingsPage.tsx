import type { ReactNode } from "react";
import { Link } from "react-router";

import { useCommand, useLab, useLive, useRenewCode, useSection } from "../../api/hooks";
import { sections } from "../../api/sections";
import type { Crosshair } from "../../api/types";
import { buttonClass, ConfirmButton } from "../../ui/Button";
import { CopyText } from "../../ui/CopyText";
import { cx } from "../../ui/classes";
import { Kbd } from "../../ui/Kbd";
import { Empty, Notice } from "../../ui/Notice";
import { NumberField } from "../../ui/NumberField";
import { Switch } from "../../ui/Switch";
import { KeysSection } from "./KeysSection";
import { MouseSection } from "./MouseSection";

/** Ce qui se règle une fois : la main, l'écran, ce qui est gardé et qui peut entrer. */
export function SettingsPage() {
  const game = useLive(({ ready, snapshot }) => (ready ? snapshot !== null : null));
  if (game === null) return null;
  return (
    <div className="px-5 pt-4 pb-12 max-sm:px-4">
      <h1 className="sr-only">Réglages</h1>
      {game ? (
        <div className="grid grid-cols-1 items-start gap-x-14 gap-y-9 lg:grid-cols-2">
          <div className="space-y-8">
            <MouseSection />
            <CrosshairSection />
            <DisplaySection />
            <RecordingSection />
          </div>
          <div className="space-y-8">
            <KeysSection />
            <NetworkSection />
          </div>
        </div>
      ) : (
        <Empty title="Aucun jeu ouvert" action={<Link className={buttonClass()} to="/resultats">Relire les résultats</Link>}>
          <p>Ces réglages sont ceux du jeu : lance AimLabs pour les voir et les changer.</p>
        </Empty>
      )}
      <About game={game} />
    </div>
  );
}

function Section({ id, title, children }: { id: string; title: string; children: ReactNode }) {
  return (
    <section aria-labelledby={id}>
      <h2 id={id} className="mb-2 text-lg">
        {title}
      </h2>
      {children}
    </section>
  );
}

// ------------------------------------------------------------------------------------------------ l'écran

const CROSSHAIRS: readonly { value: Crosshair; name: string; drawing: ReactNode }[] = [
  { value: "cross", name: "Croix", drawing: <path d="M-8 0h4M4 0h4M0 -8v4M0 4v4" strokeWidth="1.25" /> },
  { value: "dot", name: "Point", drawing: <circle r="1.5" fill="currentColor" stroke="none" /> },
  { value: "circle", name: "Cercle", drawing: <circle r="6" strokeWidth="1.25" /> },
  { value: "hidden", name: "Aucun", drawing: null },
];

function CrosshairSection() {
  const { value: display, set, refusal } = useSection(sections.display);
  if (!display) return null;
  return (
    <Section id="crosshair" title="Réticule">
      <div role="radiogroup" aria-label="Réticule" className="grid max-w-[30rem] grid-cols-4 gap-2">
        {CROSSHAIRS.map(({ value, name, drawing }) => {
          const on = display.crosshair === value;
          return (
            <button
              key={value}
              type="button"
              role="radio"
              aria-checked={on}
              onClick={() => set({ ...display, crosshair: value })}
              className={cx("overflow-hidden rounded-sm border text-sm font-[540]", on ? "border-focus" : "border-line-strong text-ink-2 hover:text-ink")}
            >
              <svg viewBox="-40 -26 80 52" aria-hidden="true" className="block w-full text-reticle" fill="none" stroke="currentColor">
                <path d="M-40 -26h80v28h-80z" fill="rgb(128 153 194)" stroke="none" />
                <path d="M-40 2h80v24h-80z" fill="rgb(51 54 56)" stroke="none" />
                {drawing}
              </svg>
              <span className={cx("block py-1", on && "bg-sky")}>{name}</span>
            </button>
          );
        })}
      </div>
      <p className="mt-1.5 text-sm text-ink-3">Il n’est jamais dans l’image donnée aux bots.</p>
      {refusal && <Notice error className="mt-1.5">{refusal}</Notice>}
    </Section>
  );
}

function DisplaySection() {
  const { value: display, set } = useSection(sections.display);
  const fps = useLive(({ snapshot }) => Math.round(snapshot?.fps ?? 0));
  const resting = useLive(({ snapshot }) => snapshot?.resting ?? false);
  if (!display) return null;
  const { fullscreen, vsync, maxFps } = display;
  const now = resting ? "Personne ne joue et aucun bot ne regarde : le jeu se repose." : `${fps} en ce moment.`;
  return (
    <Section id="display" title="Affichage">
      <div className="space-y-2.5">
        <Switch label="Plein écran" checked={fullscreen} onChange={(next) => set({ ...display, fullscreen: next })} />
        <Switch label="Synchronisation verticale" help="L’image ne se déchire plus, mais elle arrive plus tard." checked={vsync} onChange={(next) => set({ ...display, vsync: next })} />
        <div className="flex items-start gap-4">
          <div className="flex-1">
            <Switch
              label="Limiter les images par seconde"
              help={maxFps === null ? `Aucune limite${resting ? "." : " :"} ${now}` : `${now} Moins d’images, c’est un bot qui voit moins souvent.`}
              checked={maxFps !== null}
              onChange={(limited) => set({ ...display, maxFps: limited ? 240 : null })}
            />
          </div>
          {maxFps !== null && (
            <div className="w-[8.5rem]">
              <NumberField hideLabel label="Images par seconde au plus" value={maxFps} min={30} max={1000} step={10} unit="i/s" onChange={(next) => set({ ...display, maxFps: next })} />
            </div>
          )}
        </div>
      </div>
    </Section>
  );
}

// ------------------------------------------------------------------------------------------------ ce qui est gardé, qui entre

function RecordingSection() {
  const { value: recording, set, refusal } = useSection(sections.recording);
  if (recording === null) return null;
  return (
    <Section id="recording" title="Parties enregistrées">
      <Switch
        label="Enregistrer chaque partie"
        help={
          <>
            Pour dire ensuite, dans{" "}
            <Link to="/comportement" className="underline decoration-line-strong underline-offset-2 hover:text-ink">
              Comportement
            </Link>
            , si l’on a joué comme une personne ou comme un programme.
          </>
        }
        checked={recording}
        onChange={set}
      />
      {refusal && <Notice error className="mt-1.5">{refusal}</Notice>}
    </Section>
  );
}

function NetworkSection() {
  const { value: network, set, refusal } = useSection(sections.network);
  const addresses = useLive(({ snapshot }) => snapshot?.botAddresses ?? null);
  if (!network) return null;
  return (
    <Section id="network" title="Depuis une autre machine">
      <div className="space-y-3">
        <div className="space-y-2">
          <Switch
            label="Ouvrir cette interface ailleurs"
            help="Sur un téléphone ou un autre ordinateur du même réseau. L’adresse contient un code : la donner, c’est donner l’accès."
            checked={network.remoteLab}
            onChange={(remoteLab) => set({ ...network, remoteLab })}
          />
          {network.remoteLab && <RemoteUrls />}
        </div>
        <div className="space-y-2">
          <Switch
            label="Accepter les bots du réseau"
            help="Un programme lancé sur une autre machine peut se connecter au jeu. N’importe lequel : ne l’allume que chez toi."
            checked={network.remoteBots}
            onChange={(remoteBots) => set({ ...network, remoteBots })}
          />
          {network.remoteBots && addresses?.map((address) => <CopyText key={address} name="l’adresse du jeu" text={`--game ${address}`} />)}
        </div>
      </div>
      {refusal && <Notice error className="mt-1.5">{refusal}</Notice>}
    </Section>
  );
}

function RemoteUrls() {
  const urls = useLab()?.remoteUrls;
  const renew = useRenewCode();
  if (urls?.length === 0) return <p className="text-sm text-ink-2">L’accès s’ouvre… Si aucune adresse ne vient, c’est que cette machine n’est reliée à aucun réseau.</p>;
  return (
    <>
      {urls?.map((url) => <CopyText key={url} name="l’adresse de l’interface" text={url} />)}
      <ConfirmButton look="quiet" small icon="restart" className="-ml-2" disabled={renew.isPending} confirm="Faire sortir tous les autres appareils ?" onConfirm={() => renew.mutate()}>
        Changer le code
      </ConfirmButton>
      {renew.error && <Notice error>{renew.error.message}</Notice>}
    </>
  );
}

function About({ game }: { game: boolean }) {
  const lab = useLab();
  const gpu = useLive(({ snapshot }) => snapshot?.gpu ?? null);
  const view = useLive(({ snapshot }) => snapshot?.view.join(" × ") ?? null);
  const command = useCommand();
  if (!lab) return null;
  return (
    <footer className="mt-10 flex flex-wrap items-start justify-between gap-x-10 gap-y-4 border-t border-line pt-4 text-sm">
      <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-4 gap-y-1">
        <dt className="text-ink-2">Version</dt>
        <dd>{lab.version}</dd>
        {gpu && (
          <>
            <dt className="text-ink-2">Carte graphique</dt>
            <dd>
              {gpu}, {view}
            </dd>
          </>
        )}
        <dt className="text-ink-2">Résultats, parties et modèles</dt>
        <dd className="font-mono text-xs break-all">{lab.dataDir}</dd>
        <dt className="text-ink-2">Raccourcis de l’interface</dt>
        <dd className="flex flex-wrap items-center gap-x-4 gap-y-1">
          <span>
            <Kbd>1</Kbd> à <Kbd>6</Kbd> : changer de page
          </span>
          {lab.embedded && (
            <span>
              <Kbd>Échap</Kbd> : reprendre la partie
            </span>
          )}
        </dd>
      </dl>
      {game && (
        <ConfirmButton confirm="Quitter AimLabs pour de bon ?" onConfirm={() => command.mutate({ do: "quit" })}>
          Quitter le jeu
        </ConfirmButton>
      )}
    </footer>
  );
}

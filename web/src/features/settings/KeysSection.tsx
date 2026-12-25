import { useEffect, useEffectEvent, useState } from "react";

import { useLive, useSection } from "../../api/hooks";
import { useKeyName } from "../../api/keyboard";
import { sections } from "../../api/sections";
import type { Action } from "../../api/types";
import { ACTIONS, bind, conflicts, isOriginal, mouseBinding, originalBindings, unbind } from "../../domain/keys";
import { list } from "../../domain/format";
import { ConfirmButton } from "../../ui/Button";
import { cx } from "../../ui/classes";
import { Icon } from "../../ui/icons";
import { Notice } from "../../ui/Notice";

interface Listening {
  action: Action;
  /** La touche qu'on remplace. `null` : on en ajoute une. */
  replaced: string | null;
}

/** Les touches de la partie : on clique sur l'une, on appuie sur la nouvelle. */
export function KeysSection() {
  const { value: controls, set, refusal } = useSection(sections.controls);
  const params = useLive(({ snapshot }) => snapshot?.bot?.params ?? null);
  const bot = useLive(({ snapshot }) => snapshot?.bot?.name ?? null);
  const nameOf = useKeyName();
  const [listening, setListening] = useState<Listening | null>(null);

  useNextKey(listening !== null, (key) => {
    if (key && listening && controls) set({ ...controls, bindings: bind(controls.bindings, listening.action, key, listening.replaced) });
    setListening(null);
  });

  if (!controls) return null;
  const { bindings } = controls;
  const clashes = conflicts(bindings, bot && params ? { name: bot, params } : null);
  const clashing = new Set(clashes.map(({ key }) => key));

  return (
    <section aria-labelledby="keys">
      <h2 id="keys" className="text-lg">
        Touches
      </h2>
      <p className="text-sm text-ink-2">Clique sur une touche, puis appuie sur la nouvelle, au clavier ou à la souris. Échap ouvre toujours l’interface.</p>
      <div className="mt-2 space-y-1.5 empty:hidden">
        {clashes.map(({ key, uses }) => (
          <Notice key={key}>
            <strong className="font-[640]">{nameOf(key)}</strong> fait {uses.length === 2 ? "deux" : uses.length} choses à la fois : {list(uses)}.
          </Notice>
        ))}
        {refusal && <Notice error>{refusal}</Notice>}
      </div>
      <ul className="mt-2 border-t border-line">
        {ACTIONS.map(({ action, name }) => {
          const keys = bindings[action] ?? [];
          const waits = (replaced: string | null) => listening?.action === action && listening.replaced === replaced;
          return (
            <li key={action} className="flex min-h-[2.35rem] flex-wrap items-center justify-between gap-x-4 gap-y-1 border-b border-line py-1">
              <span className="font-[540]">{name}</span>
              <span className="flex flex-wrap items-center justify-end gap-1.5">
                {keys.map((key) => (
                  <span key={key} className={cx("inline-flex items-stretch rounded-sm border", waits(key) ? "border-tracer" : clashing.has(key) ? "border-kill-ink" : "border-line-strong")}>
                    <button
                      type="button"
                      aria-label={`${name} : changer la touche ${nameOf(key)}`}
                      onClick={() => setListening({ action, replaced: key })}
                      className={cx("narrow min-h-[1.65rem] min-w-[2.2rem] px-2 text-sm font-[580] hover:bg-press max-sm:min-h-10", waits(key) && "text-tracer")}
                    >
                      {waits(key) ? "appuie sur une touche" : nameOf(key)}
                    </button>
                    {!waits(key) && (
                      <button type="button" aria-label={`${name} : retirer la touche ${nameOf(key)}`} onClick={() => set({ ...controls, bindings: unbind(bindings, action, key) })} className="border-l border-line px-1 text-ink-3 hover:bg-press hover:text-ink">
                        <Icon name="cross" width="0.8em" height="0.8em" />
                      </button>
                    )}
                  </span>
                ))}
                <button
                  type="button"
                  aria-label={`${name} : ajouter une touche`}
                  onClick={() => setListening({ action, replaced: null })}
                  className={cx("min-h-[1.65rem] rounded-sm border border-dashed px-2 text-sm hover:bg-press max-sm:min-h-10", waits(null) ? "border-tracer text-tracer" : "border-line-strong text-ink-3 hover:text-ink")}
                >
                  {waits(null) ? "appuie sur une touche" : keys.length === 0 ? "aucune, en choisir une" : "+"}
                </button>
              </span>
            </li>
          );
        })}
      </ul>
      <ConfirmButton
        look="quiet"
        small
        icon="restart"
        className="mt-1.5 -ml-2"
        disabled={isOriginal(bindings)}
        confirm="Oublier les tiennes ?"
        onConfirm={() => set({ ...controls, bindings: originalBindings() })}
      >
        Remettre les touches d’origine
      </ConfirmButton>
    </section>
  );
}

function swallow(event: Event): void {
  event.preventDefault();
  event.stopPropagation();
}

/** Le clic ou le menu qui suit un appui saisi lui appartient encore : la page n'y réagit pas, jusqu'au geste d'après. */
function swallowTheRest(): void {
  const over = new AbortController();
  const options = { capture: true, signal: over.signal };
  for (const consequence of ["click", "contextmenu"]) window.addEventListener(consequence, swallow, options);
  for (const gesture of ["pointerdown", "keydown"]) window.addEventListener(gesture, () => over.abort(), options);
}

/** Attend la prochaine touche ou le prochain bouton de souris, sans que la page y réagisse. `null` : on a renoncé. */
function useNextKey(active: boolean, done: (key: string | null) => void): void {
  const finish = useEffectEvent(done);
  useEffect(() => {
    if (!active) return;
    const over = new AbortController();
    const options = { capture: true, signal: over.signal };
    const onKeyDown = (event: KeyboardEvent) => {
      swallow(event);
      swallowTheRest();
      finish(event.code === "Escape" ? null : event.code);
    };
    const onPointerDown = (event: PointerEvent) => {
      swallow(event);
      swallowTheRest();
      finish(event.pointerType === "mouse" ? mouseBinding(event.button) : null);
    };
    window.addEventListener("keydown", onKeyDown, options);
    window.addEventListener("pointerdown", onPointerDown, options);
    return () => over.abort();
  }, [active]);
}

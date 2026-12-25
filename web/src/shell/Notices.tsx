import { useLive, useLiveStore } from "../api/hooks";
import { typeset } from "../domain/format";
import { Button } from "../ui/Button";
import { Icon } from "../ui/icons";

/** Ce que le labo veut qu'on sache, tel qu'il le dit : un disque plein, un fichier abîmé. Par-dessus la page, sans la pousser, jusqu'à ce qu'on le ferme. */
export function Notices() {
  const notices = useLive((state) => state.notices);
  const live = useLiveStore();
  return (
    <div role="alert" className="fixed bottom-3 left-3 z-20 flex w-[34rem] max-w-[calc(100vw-1.5rem)] flex-col gap-2 max-sm:bottom-[4.2rem]">
      {notices.map(({ id, text }) => (
        <div key={id} className="flex items-start gap-2.5 border border-tracer bg-raised py-2.5 pr-1.5 pl-3">
          <Icon name="warning" className="mt-[0.15em] shrink-0 text-tracer" />
          <p className="min-w-0 flex-1 text-sm whitespace-pre-line wrap-anywhere">{typeset(text)}</p>
          <Button look="quiet" small icon="cross" aria-label="Fermer cet avis" onClick={() => live.dismiss(id)} className="-my-1 px-1.5" />
        </div>
      ))}
    </div>
  );
}

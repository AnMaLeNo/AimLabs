import { useRouteError } from "react-router";

import { messageOf } from "../api/http";
import { Button } from "../ui/Button";
import { Empty } from "../ui/Notice";

/** Une page a planté. La barre et le clavier, eux, restent : dans la fenêtre du jeu, il faut pouvoir reprendre la partie. */
export function Broken() {
  const error = useRouteError();
  return (
    <div className="p-6 max-sm:p-4">
      <Empty title="Cette page s’est arrêtée sur une erreur" action={<Button onClick={() => location.reload()}>Recharger l’interface</Button>}>
        <p>C’est un défaut de l’interface : le jeu et le bot continuent, et les autres pages marchent. L’erreur :</p>
        <pre className="font-mono text-xs whitespace-pre-wrap text-kill-ink">{messageOf(error)}</pre>
      </Empty>
    </div>
  );
}

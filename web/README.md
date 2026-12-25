# L'interface d'AimLabs

React 19, TypeScript, Tailwind 4, sans bibliothèque de composants ni de graphiques. Le labo (`crates/lab`) la sert sur
`http://127.0.0.1:4646` ; sur macOS et Windows, le jeu l'affiche aussi dans sa fenêtre.

```sh
npm install
npm run dev         # avec un faux labo : ni jeu ni Rust à lancer
npm run typecheck
npm test
npm run build       # dans dist/, ce que le labo embarque
npm run captures    # une image de chaque page, à cinq tailles, dans tous ses états (dans captures/)
```

`AIMLABS_LAB=http://127.0.0.1:4646 npm run dev` parle au vrai labo. Les tests et le faux labo lisent deux fichiers du
dépôt, `assets/ka/catalog.json` et `crates/core/src/settings.rs` ; la construction, elle, n'a besoin que de `web/`.

## Où est quoi

| | |
|---|---|
| `src/api/types.ts` | produit depuis Rust, ne se modifie pas à la main |
| `src/api/live.ts` | le direct : connexion, reprise, réglages demandés au jeu |
| `src/api/awaited.ts` | ce que la page sait déjà montrer et que l'API ne dit pas encore |
| `src/domain/` | ce qui se calcule sans écran : géométrie du plan, épreuves, classement, touches |
| `src/charts/` | la fiche, les courbes ; `src/ui/` les commandes |
| `src/features/` | une page par dossier |
| `dev/` | le faux labo ; il ne part pas dans la version construite |

## Ce qui tient le reste

**Le direct ne redessine que ce qui change.** Dix messages arrivent par seconde. `Live` garde les mêmes objets d'un
message à l'autre quand leur contenu n'a pas bougé ; un composant lit une petite partie de l'état avec `useLive` et ne
se redessine que si elle change. Cachée (dans la fenêtre du jeu, pendant qu'on joue), la page ferme ses connexions. Et
changer de page ne passe pas par une transition de React, que ces messages interrompraient (`useTransitions={false}`).

**Rien n'est deviné, rien n'est relu à intervalles.** Le nombre d'essais et la durée d'une épreuve viennent du jeu
(`POST /api/bench/plan`). Un résultat ou une partie qui vient d'être gardé s'annonce par le direct et prend sa place dans
la liste ; après une coupure, dont les annonces ne sont pas rejouées, tout se relit (`useKeptUpToDate`).

**Un réglage répond tout de suite.** `useSection` montre la valeur demandée sans attendre, n'envoie que la dernière
quand elles se suivent, et revient à celle du jeu, avec la raison, s'il la refuse.

**Rien ne pousse la page sous la souris.** Une épreuve, un résultat, une coupure s'annoncent dans la barre, dont la
hauteur ne change jamais (`src/shell/Bars.tsx`) ; un avis du labo se pose par-dessus la page (`src/shell/Notices.tsx`).

**Le classement ne met ensemble que ce qui se compare** (`src/domain/ranking.ts`) : la même épreuve, le même bot réglé
pareil, sur la même machine, avec la même image, le même écran, la même carte et à peu près la même cadence. Chaque ligne
dit ce qui la distingue des autres.

**Un nombre tapé ne mène nulle part.** Toute la case d'un champ prend la main, et les raccourcis 1 à 6 se taisent quand on
vient d'en toucher un (`src/ui/NumberField.tsx`, `src/shell/useShortcuts.ts`).

**Les couleurs sont celles du jeu et ont un sens** (`src/styles.css`) : le ciel pour naviguer et choisir, le jaune des
balles pour agir et tirer, le vert du réticule pour « sur la cible » et rien d'autre, le rouge pour ce qui tue ou échoue.

**Un dessin compte en pixels de base** (`src/ui/Drawing.tsx`) : il est écrit pour un texte de 14 et grandit avec la page.

## Le faux labo

`curl -X POST localhost:5173/api/faux/<situation>` le met dans un état ; la liste est `SCENARIOS`, dans `dev/lab.ts`. Comme avec le vrai, ouvrir
`/?embedded` fait croire à la page qu'elle est dans la fenêtre du jeu, jusqu'à la fermeture du navigateur.

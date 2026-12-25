# AimLabs

Un FPS dont le vrai jeu est d'écrire sa propre aide à la visée.

Tu joues une partie normale. À côté, un programme que tu as écrit (un *bot*) reçoit les images du jeu, et peut tourner la vue ou tirer. Des épreuves disent ce qu'il vaut, toujours dans les mêmes conditions. Le meilleur joueur est celui dont le programme vise le mieux.

Tout est en Rust, sauf l'interface, en React et TypeScript.

## Lancer

Il faut [Rust](https://rustup.rs) et [Node 22](https://nodejs.org), qui sert à construire l'interface (à refaire quand `web/` change).

```sh
npm --prefix web ci && npm --prefix web run build
cargo run --release
```

Le jeu s'ouvre sur son interface : c'est là qu'on choisit le terrain, l'arme, le personnage et le bot. « Reprendre » lance la partie.

**En jeu** : `ZQSD` (les touches se choisissent par leur place, pas leur lettre) pour marcher, `Maj` pour courir, `Espace` pour sauter, clic gauche pour tirer, `R` recharger, `F` inspecter l'arme, `T` revenir au départ et relever les cibles. `Verr. Maj` arme le bot, `Alt` l'arme tant qu'on la tient. **`Échap` ouvre l'interface** : dans la fenêtre du jeu sur macOS et Windows, dans le navigateur sous Linux.

L'interface est aussi sur <http://127.0.0.1:4646>, pour la garder ouverte sur un second écran. Pour l'ouvrir d'une autre machine ou d'un téléphone : Réglages, « Depuis une autre machine ».

## Écrire un bot

```sh
cargo run --release -- new-bot mon-bot
```

copie l'exemple `bots/debutant` sous ce nom : une centaine de lignes commentées, à lire puis à réécrire. Il apparaît dans l'interface, qui le compile et le lance. Le guide est dans [`bots/README.md`](bots/README.md), avec la marche à suivre pour un autre langage que Rust.

| Bot livré | Ce qu'il fait |
|---|---|
| `debutant` | Trouve les têtes sans réseau de neurones. L'exemple à lire. Il vise, et ne tire que si on allume « Tirer » |
| `tireur` | Ne touche pas à la vue : tire à l'instant exact où le réticule sera sur la cible |
| `viseur` | Amène le réticule sur la cible la plus proche et l'y garde |

Les deux derniers se servent du détecteur, le réseau de neurones du jeu. Sous Linux et Windows, il lui faut une carte NVIDIA pour aller vite, et sa première compilation prend une dizaine de minutes ; sur un Mac, il tourne sur le Neural Engine.

À quelle vitesse `tireur` touche encore, d'une seule balle, une cible qui traverse l'écran (RTX 3080 et MacBook Air M5, 1440p) :

| | de l'image à la commande | vitesse limite |
|---|---|---|
| Jeu sur le PC, bot sur le Mac, câble | 1,7 ms | 748 m/s |
| Tout sur le Mac | 1,5 ms | 663 m/s |
| Tout sur le PC | 1,5 ms | 506 m/s |

## Le mesurer

Trois épreuves, à lancer depuis l'interface ou du terminal, sans fenêtre :

| | La question | Pour un bot qui |
|---|---|---|
| **Traversée** (`crossing`) | Jusqu'à quelle vitesse la cible peut-elle passer sous le réticule sans lui échapper ? | tire |
| **Situations** (`situations`) | Dix moments d'une vraie partie, la vue bougée par un joueur simulé : tire-t-il au bon instant ? | tire |
| **Visée** (`aim`) | Combien de temps pour rejoindre une cible, et la suit-il ? | vise (ou toi, à la souris) |

```sh
cargo run --release -- bench crossing --bot debutant --param fire=true --param aim=false --heights head
cargo run --release -- bench crossing --ceiling     # le plafond : le jeu joue lui-même, en sachant tout
cargo run --release -- runs                         # les résultats gardés
```

`bench --help` et `bench crossing --help` disent le reste : bot distant, réglages, taille d'écran, JSON ; distances, hauteurs, vitesse fixe.

## Le bot sur une autre machine

Dans les Réglages, autorise les bots d'une autre machine ; l'interface donne l'adresse. Puis, là-bas, dans un clone du dépôt :

```sh
cargo run --release -p debutant -- --game 192.168.1.10
```

Le même programme marche des deux façons, sans rien y changer. Les images voyagent sans perte. Un câble vaut mieux que le Wi-Fi. La première fois, macOS demande s'il peut accéder au réseau local : sans cela, le bot ne trouve pas le jeu.

## Où est quoi

[`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) dit qui fait quoi et pourquoi. En deux mots : `crates/core` décide, `crates/scene` dessine, `crates/game` fait le lien avec la fenêtre et le bot, `crates/bridge` est la bibliothèque des bots, `crates/lab` et `web/` sont l'interface.

```sh
cargo test --workspace                                     # sans carte graphique
cargo test --workspace -- --ignored                        # avec
UPDATE_TYPES=1 cargo test -p aimlabs-lab --test types      # après un changement des types que lit l'interface
npm --prefix web run dev                                   # l'interface seule, avec un faux jeu
```

Réglages, résultats, parties enregistrées et modèles entraînés sont dans le dossier de données de ta session (`~/.local/share/aimlabs`, `~/Library/Application Support/AimLabs`, `%APPDATA%\AimLabs\data`), ou là où le dit `--data`.

## Les modèles 3D

Personnages et armes viennent de [Kingdom Archives](https://kingdomarchives.com/models) et appartiennent à Riot Games ; projet non commercial. `cargo run --release -- fetch-assets` télécharge ceux qui manquent, personnages sortis depuis compris. Voir [`assets/README.md`](assets/README.md).

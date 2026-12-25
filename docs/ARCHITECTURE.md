# Architecture

AimLabs est un FPS dont le vrai jeu est d'écrire sa propre aide à la visée. Le jeu montre ses images à un **programme de visée**, un *bot*, et applique ses décisions ; des **épreuves** reproductibles disent ce qu'il vaut.

```
                     ┌──────────────────────── aimlabs (un seul programme) ─────────────────────────┐
                     │                                                                              │
  souris, clavier ──►│  game (Bevy)                      core                                       │
                     │  fenêtre, rendu, HUD   ◄────────  simulation, épreuves, joueur simulé,       │
                     │  capture sur le GPU               analyse du comportement                    │
                     │      │ pixels    ▲ commandes                                                 │
                     │      ▼           │                                                           │
                     │  bridge (serveur)                 lab                                        │
                     │      │           ▲                interface web, résultats, lancement des    │
                     │      │           │                bots, entraînement du détecteur            │
                     └──────┼───────────┼──────────────────────────▲────────────────────────────────┘
                        TCP │           │                          │ HTTP + WebSocket
                     ┌──────▼───────────┴──────┐          ┌────────┴─────────┐
                     │  un bot                 │          │  web (React)     │
                     │  bridge (client)        │          │  dans la fenêtre │
                     │  + detector, ou autre   │          │  du jeu ou dans  │
                     └─────────────────────────┘          │  un navigateur   │
                      ici, ou sur une autre machine       └──────────────────┘
```

| Dossier | Rôle | Dépend de |
|---|---|---|
| `crates/core` | Tout ce qui décide : visée, tirs, cibles, scénarios, épreuves, joueur simulé, analyse du comportement. Ni carte graphique, ni réseau, ni horloge | – |
| `crates/bridge` | Le pont : les messages (`wire`), le côté bot (`Game`), le côté jeu (`Server`) | core |
| `crates/assets` | Le catalogue des personnages et des armes, leur forme exacte, leur téléchargement | core |
| `crates/detector` | Le réseau qui trouve les cibles : architecture, entraînement, évaluation, exécution | – |
| `crates/scene` | Dessine ce que décrit une `Picture` : décor, personnages, arme, effets. Sert au jeu et au studio, qui rend les images d'entraînement | core, assets |
| `crates/game` | Le jeu : fenêtre, entrées, capture, HUD. Traduit `core` en images et l'écran en pixels pour le pont | core, bridge, assets, scene, lab |
| `crates/training` | Un programme à part, que le labo lance : entraîne le détecteur sur des scènes tirées au sort et dessinées par le studio | assets, core, detector, scene, lab |
| `crates/lab` | Le labo : serveur web, résultats sur le disque, lancement des bots et des entraînements | core, detector (sans ses moteurs) |
| `crates/app` | Le programme `aimlabs` et sa ligne de commande : il assemble le reste | tous, sauf training |
| `bots/*` | Les bots livrés, et ceux qu'on écrit | bridge, et detector pour ceux qui voient par lui |
| `web/` | L'interface, en React et TypeScript | types produits par `core` et `lab` |

## Les choix qui tiennent le reste

**Le temps est continu.** `core` avance par pas de la durée qu'on lui donne et traite les évènements à leur instant exact *à l'intérieur* du pas : une commande reçue 0,4 ms après l'image précédente tire avec les positions de cet instant-là, pas avec celles de l'image suivante. Rien ne dépend de la cadence d'affichage, et rien ne bouge par à-coups de 1/60 s.

**Une seule vérité : le personnage dessiné.** Une balle touche si elle rencontre le maillage affiché, et la partie du corps vient des os qui portent le triangle touché. Il n'y a pas de boîtes invisibles à accorder avec l'image : ce qu'un bot voit est ce qu'il peut toucher.

**Le réticule et le HUD ne sont jamais dans l'image d'un bot.** Le réticule est toujours au centre : le dessiner n'apprendrait rien et cacherait les cibles lointaines.

**Le GPU ne rapatrie que ce qu'on regarde.** Le bot demande un rectangle au milieu de l'écran ; le jeu le découpe (et le réduit si on veut) sur la carte graphique, puis lit ce petit tampon seul.

**Le rendu est à nous.** Bevy porte l'application (ECS, boucle, accès à la carte graphique), mais ne dessine pas : un soleil, un sol, quelques personnages n'ont pas besoin de son moteur, et le nôtre montre quatre fois plus d'images sur un MacBook. Il dessine aussi 64 petites scènes d'un coup, ce qui nourrit l'entraînement à dix mille images par seconde.

**Un seul pont, local ou distant.** Le bot se connecte en TCP. Sur la même machine l'image arrive brute ; à travers le réseau, en bandes QOI sans perte, envoyées au fil de l'encodage : le bot voit les pixels exacts, et c'est plus rapide que le JPEG. Son code ne change pas.

**Tirer à un instant, pas « maintenant ».** Un bot peut demander « tire 6,2 ms après ce que montrait cette image » (`FireAt`). Le jeu exécute à l'instant dit : la gigue du réseau ne fait plus rater un tir bien calculé.

**Armer est l'affaire du jeu.** La touche qui active l'assistance, celle qui l'active tant qu'on la tient, les touches des réglages d'un bot : tout est dans le jeu. Un bot ne fait que voir et décider.

**Un bot déclare ses réglages.** L'interface les montre et les transmet pendant qu'il tourne ; chaque résultat garde ceux avec lesquels il a été obtenu.

**Un bot sait ce qu'un joueur sait de lui-même.** Avec chaque image viennent son instant et l'orientation de la vue : de quoi mesurer une vitesse juste sans deviner la latence. Où sont les cibles, il doit le voir. La règle `truth` le lui dit, pour mettre un bot au point ; un résultat obtenu ainsi ne se compare pas aux autres, et le dit.

## `core` : la simulation

Repère : mètres, Y vers le haut, départ face à −Z. Lacet positif à gauche, tangage positif vers le haut, en radians dans le code, en degrés aux frontières. Temps en secondes (`f64`) depuis le lancement.

```rust
let mut sim = Sim::new(roster, settings);              // roster : la forme des personnages et les armes (voir assets)
let report = sim.step(Step { now, mouse, held, pressed, commands: &commands });
sim.view(); sim.targets(); sim.walls();                // ce que le jeu dessine
report.events                                          // tirs, touches, fin d'épreuve… ce qui fait du bruit ou se compte
report.frame                                           // le numéro de l'image qui montrera cet état
```

* `Shape` : la forme d'un personnage en pose neutre — triangles, zone de chacun, arbre de boîtes pour les rayons, points de surface pour la visibilité. `Shape::mannequin()` en donne une sans fichier, pour les tests.
* Le registre des images garde, pour chaque numéro, l'instant, la vue et ce qui était sous le réticule : c'est lui qui juge un `Mark`, traduit un `AimAt` et date un `FireAt`.
* Une épreuve est un état que `Sim::step` fait avancer. Elle fige ou confie la vue (au joueur simulé, au bot), déplace les cibles, et rend un `BenchResult`.
* L'enregistreur garde souris, bouton, ce qui est visible, ce qui est sous le réticule et les tirs ; `behavior` en tire le rapport.
* Tout hasard vient d'une graine.

## `bridge` : le pont

Le détail des messages est dans `wire.rs`. Côté bot :

```rust
let mut game = Bot::new("Tireur").version(env!("CARGO_PKG_VERSION"))
    .toggle("anticipate", "Anticiper", "Tire là où la cible sera.", true)
    .slider("confidence", "Confiance minimale", "…", 0.0..=1.0, 0.05, "", 0.5)
    .sees(Vision::square(384))
    .connect()?;                                      // AIMLABS_GAME, ou --game hôte:port, ou cette machine

while let Some(frame) = game.next_frame()? {          // la plus récente ; celles qu'on n'a pas eu le temps de voir sont sautées
    if frame.on_target() { game.fire()?; }
}
```

Côté jeu, `Server` tient un client à la fois, reçoit les commandes avec leur instant d'arrivée et envoie l'image la plus récente dès que le client a de la place : une image qui ferait la queue ne serait que du retard.

## `game` : le jeu

Une image, dans l'ordre : entrées et commandes → `Sim::step` → rendu dans une texture à la taille de l'écran → **découpe pour le bot sur le GPU** → HUD → affichage. Un fil dédié attend la fin du GPU et donne les octets au pont sans attendre l'image suivante ; un autre attend l'écran, que le jeu n'attend jamais. La même chaîne tourne **sans fenêtre** (`aimlabs bench --view 1920x1080`) : mêmes pixels, même code.

L'image de la partie n'a que huit bits par couleur, et pas de grain : elle se compresse mieux pour un bot distant. Les bandes qui se verraient dans ses dégradés s'effacent à l'affichage, pour le joueur seul. Une épreuve ne commence qu'avec son bot et tous les modèles qu'elle montre ; s'il en manque un, elle s'arrête et dit pourquoi, plutôt que de mesurer un mannequin.

## `scene` : ce qui se voit

La scène dessine une `Picture`, qui dit tout ce que l'image doit montrer. Le **studio** en dessine d'autres, tirées au sort, avec la zone exacte de chaque pixel : c'est de là que le détecteur apprend. Un test compare les deux au jeu et à `core` : ce qu'on voit est ce qu'on touche, et ce que le détecteur apprend est ce que le jeu montre.

## `lab` et `web` : l'interface

Le jeu sert l'interface sur `http://127.0.0.1:4646`. Échap l'affiche dans la fenêtre du jeu, par la vue web du système, sur macOS et Windows ; sous Linux, dans le navigateur (WebKitGTK ne sait pas se poser dans une fenêtre Wayland, et reste opaque sous X11). Elle s'ouvre aussi depuis une autre machine, et sans jeu lancé (`aimlabs lab`) pour relire des résultats. Les adresses et les types sont dans `crates/lab/src/api.rs` ; un test vérifie que `web/src/api/types.ts` en est la traduction, et la réécrit avec `UPDATE_TYPES=1`.

## Conventions

* Rust 2024, `~/.cargo/bin/cargo` (rustup). `cargo fmt`, `cargo clippy --workspace --all-targets` sans avertissement, pas de `unwrap()` hors des tests.
* Code en anglais, commentaires et textes en français. Un commentaire dit ce que le code ne montre pas : une contrainte, une unité, un pourquoi. Pas de commentaire qui répète la ligne.
* Pas de code mort, pas de compatibilité avec l'ancienne version, pas d'option « au cas où ».
* Une erreur que l'utilisateur peut voir dit ce qui s'est passé et quoi faire, en français.
* Les tests vérifient un comportement, pas une implémentation. Ce qui demande une carte graphique est marqué `#[ignore = "carte graphique"]`.

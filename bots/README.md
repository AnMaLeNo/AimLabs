# Les bots

Un *bot*, ou programme de visée, reçoit les images du jeu et lui répond par des décisions : tourner la vue, tirer. Chacun a son dossier ici ; le labo les y trouve et sait les lancer.

| Dossier | Ce qu'il fait |
|---|---|
| `debutant/` | Trouve les têtes sans réseau de neurones, vise ou tire. **C'est l'exemple à lire en premier** |
| `tireur/` | Ne touche jamais la vue : il tire à l'instant où le réticule passe au milieu de la cible, que ce soit ta main ou elle qui bouge |
| `viseur/` | Amène le réticule sur la cible la plus proche et l'y garde, même quand elle change de sens ; il tire si tu le lui permets |

Les deux derniers voient avec le détecteur du dépôt. Leur décision tient dans un seul fichier, `trigger.rs` et `aim.rs`, séparé de la connexion au jeu : c'est ce qui permet de l'essayer sans lui.

## En écrire un

`cargo run --release -- new-bot mon-bot`, ou l'interface, copie `debutant/` sous ce nom. Il ne reste qu'à réécrire `src/main.rs`, et la phrase de `bot.toml` qui le décrit. Quand tu le changes, augmente la version de son `Cargo.toml` : l'interface classe chaque version à part, et tu verras si tu progresses.

**Avec un réseau de neurones**, inspire-toi de `viseur/`. Le crate `aimlabs-tracking` fait ce que ces programmes ont en commun :

* `Eye` regarde une image avec le détecteur et le modèle choisi dans l'interface. Si ce modèle ne s'ouvre pas, il garde celui d'avant et le dit dans le journal ;
* `People` reconnaît les gens d'une image à l'autre. Pour chacun, `zone(part, time)` dit où sera sa tête ou son corps à cet instant, et `zone.miss(aim)` à combien du milieu on passe en regardant là ;
* `Path` mesure une trajectoire, celle de la main du joueur par exemple ;
* `rehearsal` joue une épreuve entière en temps simulé, avec les retards d'un vrai programme et un œil calculé. C'est de loin la façon la plus rapide de mettre au point une décision : `cargo test --release -p tireur -- --ignored --nocapture` donne en quelques secondes ce que vaut un changement, sans carte graphique.

**Sans**, le squelette suffit :

```rust
use aimlabs_bridge::{Bot, Result, Vision};

fn main() -> Result<()> {
    let mut game = Bot::new("Tireur")                     // son nom, sous lequel le jeu garde ses réglages
        .version(env!("CARGO_PKG_VERSION"))
        .slider("margin", "Marge", "Jusqu'où tirer autour de la cible.", 0.0..=1.0, 0.05, "", 0.5)
        .sees(Vision::square(384))                        // 384 pixels de côté, autour du réticule
        .connect()?;                                      // attend le jeu s'il n'est pas lancé

    loop {
        let frame = game.next_frame()?;                   // la plus récente ; les autres sont sautées
        if let Some([x, y]) = find(&frame, game.slider("margin")) {
            game.aim_at(&frame, x, y)?;
        }
    }
}
```

Tout le reste est dans la documentation du pont : `cargo doc -p aimlabs-bridge --open`. L'essentiel :

* **`frame`** donne les pixels (`pixels()`, `rows()`, `pixel(x, y)`), l'instant (`time()`), la vue (`yaw()`, `pitch()`, `focal()`). `direction(x, y)` dit où se trouve, dans le monde, ce que montre un point de l'image : entre deux images, elle ne change que si la cible bouge, même quand la vue tourne. L'écart entre deux directions (`turn_to`), divisé par l'écart entre deux `time()`, est une vitesse.
* **`game.aim_at(&frame, x, y)`** désigne un point de cette image-là : le jeu y amène le réticule, même si la vue a tourné entre-temps. C'est plus sûr que `turn`, qui s'ajoute à ce que la vue a fait depuis.
* **`game.fire_at(&frame, 0.0062)`** tire 6,2 ms après l'instant de l'image. Le jeu exécute à cet instant exact : ni le réseau ni le système ne font plus rater un tir bien calculé.
* **`game.draw(&frame, …)`** montre ce que le programme voit, par-dessus le jeu et dans l'interface ; `game.log(…)` écrit dans son journal.
* **Une image peut être plus petite que demandé** : écran trop petit, ou finesse limitée par les règles. Lis toujours `width()` et `height()`.
* **Un réseau de neurones qui tourne sur la carte graphique du jeu** attend derrière chaque image qu'elle dessine. Dis combien d'images tu regardes par seconde, avec le `max_rate` de `Vision` : le jeu n'en dessinera pas davantage. `Eye::follow` le fait pour toi, d'après la durée d'un regard.
* **Armer n'est pas ton affaire.** Le jeu ignore les commandes tant que l'assistance n'est pas armée ; `frame.armed()` le dit. Il ignore aussi un tir pendant que l'arme se réarme ou se recharge ; `frame.ready()` dit qu'elle est prête.
* **Le jeu peut être relancé pendant que ton bot tourne** : il se reconnecte seul, et `time()` repart de zéro. Oublie alors ce que tu suivais.
* Pour essayer une détection sans jeu, `Frame::new` fabrique une image à partir de pixels : regarde les tests de `debutant/`.

`bot.toml` dit au labo ce qu'il doit montrer et lancer, depuis la racine du dépôt :

```toml
name = "Tireur"
description = "Une phrase : ce qu'il fait, et comment."
run = ["cargo", "run", "--release", "--quiet", "-p", "tireur"]
```

## Le lancer

De l'interface : la liste des bots, bouton Lancer. Il se compile d'abord, et le journal montre ce que dit cargo. D'un terminal :

```sh
cargo run --release -p debutant                          # le jeu est sur cette machine
cargo run --release -p debutant -- --game 192.168.1.181  # ou ailleurs (port 7777 si on ne le dit pas)
cargo run --release -p debutant -- --help                # ses options, et ce qu'on peut y régler
```

Sans `--game`, le bot regarde la variable `AIMLABS_GAME`, puis cette machine. Il attend le jeu s'il n'est pas lancé et se reconnecte s'il redémarre.

**Où ?** Avec `tireur`, de l'instant que montre une image à la décision reçue par le jeu, il se passe 1,5 ms quand les deux sont sur la même machine, un MacBook Air M5 ou un PC avec une RTX 3080, et 1,7 ms quand le jeu est sur ce PC et lui sur ce Mac. C'est pourtant là qu'il touche les cibles les plus rapides : la carte du PC est toute au jeu, qui montre 3 600 images par seconde au lieu de 700.

**D'une autre machine**, avec le dépôt et Rust sur celle-ci :

1. dans les réglages du jeu, permets les bots d'une autre machine : l'interface montre alors l'adresse à donner à `--game` ;
2. sur un Mac, l'app qui lance le bot (le Terminal) doit avoir droit au réseau local : Réglages Système, Confidentialité et sécurité, Réseau local. Sans ce droit, le jeu paraît injoignable alors que tout le reste marche.

Les images voyagent alors compressées, mais sans perte : le bot voit exactement les mêmes pixels.

## Dans un autre langage

Le pont est une connexion TCP et quelques messages, décrits dans [`crates/bridge/src/wire.rs`](../crates/bridge/src/wire.rs). Un bot complet en Python, sans rien installer : il tire quand le pixel sous le réticule est rouge. Enregistre-le sous `bots/python.py` :

```python
import json, os, socket, struct

host, port = os.environ.get("AIMLABS_GAME", "127.0.0.1:7777").split(":")   # le labo dit où est le jeu
game = socket.create_connection((host, int(port)))
game.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)

def send(kind, body=b""):
    game.sendall(struct.pack("<II", kind, len(body)) + body)

def read(count):
    data = bytearray()
    while len(data) < count:
        part = game.recv(count - len(data))
        if not part:
            raise SystemExit("le jeu a coupé")
        data += part
    return bytes(data)

send(1, json.dumps({                                              # Hello
    "protocol": 3, "name": "Python", "version": "1", "host": socket.gethostname(), "params": [],
    "vision": {"region": [64, 64], "image": [0, 0], "encoding": "raw", "maxRate": 0},
}).encode())

while True:
    kind, length = struct.unpack("<II", read(8))
    body = read(length)
    if kind == 17:                                                # Frame
        frame, time_us, width, height, _, armed, ready, focal, yaw, pitch, truth, size = struct.unpack_from("<QQHHBBBxfffII", body)
        send(3, struct.pack("<Q", frame))                         # Received : le jeu peut envoyer la suivante
        pixels = body[64 + truth:]
        center = 3 * (height // 2 * width + width // 2)
        red, green, blue = pixels[center:center + 3]
        if red > green + 50 and red > blue + 50:
            send(4, struct.pack("<QIffIQ", frame, 3, 0, 0, 0, 0))  # Commands : Fire
        send(5, struct.pack("<QI4x", frame, 0))                   # Thought : fini avec cette image
    elif kind == 32:                                              # Alive : toujours là ?
        send(32)
    elif kind == 20:                                              # Goodbye
        raise SystemExit(json.loads(body))
```

Pour que le labo le montre et le lance, décris-le dans `bots/python.toml`, à côté :

```toml
name = "Python"
description = "Tire quand le pixel sous le réticule est rouge."
run = ["python3", "bots/python.py"]
```

**Pas de dossier pour lui dans `bots/`** : cargo prend chacun de ces dossiers pour un programme en Rust, et s'il en trouve un sans `Cargo.toml`, il ne compile plus rien, ni les autres bots ni le jeu. Le labo le dit quand cela arrive. Un programme en plusieurs fichiers se range donc où tu veux ailleurs, et `run` le lance de là.

À travers le réseau, demande `"encoding": "qoi"` : l'image arrive en bandes, chacune un fichier [QOI](https://qoiformat.org), que presque tous les langages savent lire. En brut, un carré de 384 pixels ne tient pas à 500 images par seconde sur un réseau à 1 Gb/s.

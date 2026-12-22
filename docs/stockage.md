# Stockage : les données propres des apps

Une app Hubio range les **documents de l'utilisateur** dans des fichiers sous
`~` (outils `fs_*`), que les agents lisent et que les hubs rangent. Pour **son
propre état** (réglages, dernière vue, index, cache, données structurées),
elle a aussi, depuis la décision 35, un clé-valeur et une base SQLite gardés
par le cœur. Règle : si l'on voudrait l'ouvrir avec une autre app ou le
confier à un agent, c'est un fichier.

Code : `crates/hubio-core/src/appdata.rs`. Étude (état des lieux, état de
l'art Android, iOS, Flatpak, navigateurs, Spin) : le doc « Stockage des apps
et de l'OS » du projet.

## Où, et qui y touche

- `<state>/appdata/<id de l'app>/kv.db` et `app.db` (`/var/lib/hubio/appdata`
  dans l'image ; sans `hubiod --state`, en mémoire). Hors du dossier
  personnel : aucun outil de fichiers, donc aucun agent, n'y arrive.
- Un fichier par app : une app ne voit jamais les données d'une autre.
- Seul le cœur ouvre ces bases, au nom de l'app que le pont du shell a fixée
  (`app_tool`), jamais au nom d'un agent.
- Dans une app, `localStorage`, `sessionStorage` et `indexedDB` du moteur
  sont coupés (`hubio://app/` y serait une seule origine pour toutes les
  apps, et rien ne serait sauvegardé ni effaçable). L'accueil (`hubio://ui/`)
  et les apps Web gardent ceux du moteur.

## Droits

| Droit | Ce qu'il ouvre |
|---|---|
| `storage:kv:readwrite` | le clé-valeur de l'app (`storage_get`, `storage_set`, `storage_delete`, `storage_list`, `storage_usage`) |
| `storage:db:readwrite` | la base SQLite de l'app (`db_query`, `db_exec`, `db_batch`) |

Déclarés dans `hubio.toml` (approuvés avec les autres pour une app générée).
Ils ne portent que sur l'espace de l'app : pas de question à l'utilisateur,
comme `localStorage` sur le Web. Une règle « refuser » de l'utilisateur
(`policy.toml`) l'emporte, comme pour les fichiers. Les apps restent
utilisables dans la vue d'un hub : c'est leur état, pas une ressource du hub.

## Le SDK

```js
import { storage, persisted, db } from "hubio://sdk/hubio.js";

await storage.set("prefs/theme", { dark: true });     // valeur JSON
const theme = await storage.get("prefs/theme", {});   // ou la valeur par défaut
await storage.list("prefs/");                         // clés ; { values: true } → [{ key, value }]
const width = persisted("sidebar-width", 280);        // store Svelte gardé

await db.migrate([
  ["CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT NOT NULL, done INTEGER DEFAULT 0)"],
  ["CREATE VIRTUAL TABLE items_fts USING fts5(name)"],
]);
await db.exec("INSERT INTO items (name) VALUES (?1)", ["milk"]);
const rows = await db.query("SELECT * FROM items WHERE done = ?1", [0]); // [{ id, name, done }]
await db.batch([{ sql: "...", params: [] }, { sql: "..." }]);            // tout ou rien
```

Docs (sans module) a la même chose dans son `hubio.js` : `hubio.storage.get`
et `hubio.storage.set`.

## Limites et garde-fous

- Clé : 1 à 256 octets ; valeur : 64 Kio en JSON ; clé-valeur : 10 Mio.
- Base : 200 Mio (`max_page_count`) ; une requête s'arrête au bout d'une
  seconde ; 1000 lignes par réponse ; 100 instructions par lot.
- Une instruction par appel. `db_query` ne fait que lire. `db_batch` est une
  transaction (la seule : l'app n'écrit ni `BEGIN`, ni `COMMIT`, ni
  `SAVEPOINT`).
- L'authorizer de SQLite refuse `ATTACH`, `load_extension`, `ANALYZE`, les
  tables et vues temporaires (elles échapperaient au quota), les tables
  virtuelles autres que FTS5 et les `PRAGMA` hors de `user_version`,
  `data_version`,
  `table_info`, `table_xinfo`, `table_list`, `index_list`, `index_info`,
  `foreign_keys`, `foreign_key_list`, `foreign_key_check`.
- Paramètres `?1`, `?2`… : JSON → SQLite (booléen en 0/1, objet ou tableau en
  texte JSON) ; un BLOB revient en `{"$hex": "…"}`. Une réponse fait au
  plus 4 Mio (`truncated`). `RETURNING` est permis dans `db_exec`.
- Mode défensif de SQLite (pas d'écriture des tables internes, de FTS5 ou
  des statistiques) et schéma non fiable (`trusted_schema = OFF`).
- Limite connue : une requête tourne sous le verrou du cœur. Elle est bornée
  à une seconde, mais certaines opérations d'un seul tenant (reconstruire un
  gros index FTS5) ne s'interrompent pas ; les sortir du verrou est à faire.

## Sauvegarde, restauration, effacement, audit

- Avant la première écriture du jour, le cœur copie la base (API de
  sauvegarde de SQLite) dans `snapshots/kv-<jour>.db` / `app-<jour>.db` ;
  7 copies gardées.
- Page Components, fiche d'une app : la place prise, « Restore as it was
  on … » (l'état présent devient la copie du jour) et « Clear its data ».
  Méthodes du cœur (audience utilisateur) : `app_data`, `app_data_restore`,
  `app_data_clear`. Avant une restauration, l'état présent est gardé
  (`before-restore`) : on peut revenir en arrière une fois.
- Supprimer une app supprime ses données ; la désactiver les garde.
- Audit : pas une ligne par écriture (c'est l'état de l'app, pas un document),
  mais les refus (`app_storage`, `ok: false`), les quotas pleins, les
  restaurations (`app_data_restored`) et les effacements
  (`app_data_cleared`). Les documents gardent leurs versions dans
  `~/.hubio/versions` (`fs_save`).

## Pas encore

- Composants WASM : pas de stockage (pas de WASI, décision 13). Une interface
  du genre `wasi:keyvalue` sur les mêmes bases viendra si un service en a
  besoin.
- Exporter les données d'une app ; les inclure dans une sauvegarde du
  système.
- Chercher dans l'activité (l'audit) depuis Super+K.

# Stockage du cœur

Le cœur garde son état en fichiers sous `<state>` (`/var/lib/hubio`, 0700) :

| Donnée | Où | Forme |
|---|---|---|
| Tâches, threads, demandes, accords | `tasks/<id>/journal.jsonl` | journal d'événements, **source de vérité**, rejoué au démarrage |
| Texte des demandes, réponses, résultats d'outils | `blobs/` | blocs chiffrés (XChaCha20-Poly1305), effacés après la durée de Settings › Privacy |
| Recherche dans les conversations | `index.db` | SQLite FTS5, **une vue** du journal (décision 36) |
| Mémoire de Hubio | `memory.db` | SQLite, **une source** : les souvenirs et leurs étiquettes (décision 44, [memoire.md](memoire.md)) |
| Activité | `audit.jsonl` | lignes chaînées par SHA-256, gardées à part ; les textes (demandes, réponses, raisons) sont dans `blobs/`, la ligne ne porte que leur empreinte. Restent en clair : les noms (hub, composant), les chemins et les messages d'erreur |
| Hubs, Home, récents, composants, réglages | `hubs.json`, `home.json`, `recent.json`, `components.json`, `settings.json` | petits fichiers réécrits d'un coup |
| Données des apps | `appdata/<id>/` | SQLite par app (plus haut) |

## L'index de recherche (`crates/hubio-core/src/index.rs`)

- Chaque demande (`task_created`) et chaque réponse (`task_completed`) est
  ajoutée à `index.db` au moment où le cœur l'écrit au journal. L'index
  garde le numéro du dernier événement lu : au démarrage, il lit ce qui
  manque ; perdu ou d'une autre version, il se refait depuis le journal.
- `search {query, limit}` (audience utilisateur) : une entrée par
  conversation (la conversation avec Hubio, ou un thread), avec un extrait.
  Mots cherchés comme préfixes, sans accents ni casse ; rien de ce qu'on
  tape n'est pris pour un opérateur FTS5. Super+K le montre sous « In
  conversations ». Aucun agent n'y a accès.
- Le texte indexé est en clair dans `index.db` (lisible du seul compte du
  cœur), alors que les blocs du journal sont chiffrés. Le chiffrer
  (SQLCipher, ou la clé du journal) est une piste.

La même base porte le catalogue de l'OS (tout ce qui existe et ses liens) :
voir [catalogue.md](catalogue.md).

## Garder les conversations (Settings › Privacy)

- 30 jours (défaut), un an ou toujours (`history.keep_days`, 0 = toujours),
  gardé dans `settings.json`, qui passe devant `hubiod --retention-days`.
- Raccourcir efface tout de suite les blocs et les entrées d'index plus
  vieux ; c'est audité (`history_changed`). Les lignes de
  l'audit restent (qui a fait quoi, quand) ; leurs textes, rangés en blocs,
  s'effacent avec les conversations. Ce qui a été écrit avant ce changement
  (2026-12-22) reste en clair dans le fichier.

## Pourquoi pas tout en SQLite

Le journal d'événements reste en lignes JSON : il est simple, ajouté en fin
de fichier avec `fsync`, rejoué tel quel, et sert à l'annulation. Les petits
fichiers d'état (hubs, Home…) sont lus une fois et réécrits rarement : une
base n'y apporterait rien aujourd'hui. Ce qui manquait, c'était un index :
on peut la jeter sans rien perdre. La mémoire de Hubio (`memory.db`), elle,
est une source : elle ne se refait pas.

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

Notes (sans module) a la même chose dans son `hubio.js` : `hubio.storage.get`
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
- La base du cœur lui-même (hubs, Home, index des threads et de l'activité
  pour la recherche) : lot suivant.

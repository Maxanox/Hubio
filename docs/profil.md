# Le profil de l'utilisateur

Des champs typés sur l'utilisateur (prénom, téléphone, ville…), **vides**
tant que personne ne les remplit. Un souvenir ([memoire.md](memoire.md)) est
une phrase pour un modèle ; un champ a un nom et un format, sur lesquels du
code peut compter : le Home dit « Hello, Maxence », une app d'en-têtes de
lettres lit l'adresse qu'on lui a permise. Décision 76. Code :
`crates/hubio-tools/src/profile.rs` (la liste, les formats, les outils),
`crates/hubio-core/src/profile.rs`.

## Les champs

| Champ | Format | Hubio le reçoit (défaut) |
|---|---|---|
| `first_name`, `last_name`, `nickname`, `pronouns` | texte | toujours |
| `birth_date` | `1998-04-23` | au besoin |
| `email` | `nom@exemple.fr` | au besoin |
| `phone` | international, `+33612345678` | au besoin |
| `street`, `postal_code` | texte | au besoin |
| `city` | texte | toujours |
| `country` | ISO 3166, `FR` | toujours |
| `language` | BCP 47, `fr`, `en-GB` | toujours |
| `occupation`, `organization` | texte | toujours |

Le cœur vérifie et normalise chaque valeur : « 0033 6 12 34 56 78 » devient
`+33612345678`, « fr » devient `FR` pour un pays. Ce qui ne va pas dans le
format est refusé avec un exemple. Une valeur : 200 caractères au plus.

**Ajouter un champ** : une ligne dans `fields!` (`profile.rs` de
`hubio-tools`), et son groupe dans `ProfileSettings.svelte` (sinon il se
montre sous « Other »). Un identifiant ne change plus : les droits des apps
le nomment.

## Où

Dans `memory.db` : la table `profile`, et `profile_history` (la ligne
d'avant un changement de Hubio, pour le défaire). Mêmes garanties que les
souvenirs : une valeur effacée ou réécrite par l'utilisateur ne laisse rien
derrière elle. Celle que Hubio remplace ou vide reste le temps de pouvoir
défaire ; Settings › Profile le dit et l'efface pour de bon (« Keep »,
« Erase it for good »). Et ni l'événement `profile_changed` de l'audit, ni l'entrée
d'annulation, ni la raison d'un appel n'ont la valeur, seulement le nom du
champ.

## Qui écrit

- **L'utilisateur**, dans Settings › Profile. Un champ s'enregistre quand on
  le quitte.
- **Hubio**, avec `profile_set` (`memory:profile:write`, un champ par
  appel ; `null` vide le champ), quand l'utilisateur le lui dit. La réponse
  montre « Saved in your profile: … », et tout se défait. Le réglage « Ask me
  each time » de Settings › Memory vaut aussi ici, et mémoire coupée, Hubio
  ne lit ni n'écrit.

Jamais une tâche qui a lu du contenu non fiable, même avec un accord
(refusé d'emblée, sans rien demander) : l'OS
et les apps tiennent ces valeurs pour vraies. Un champ rempli par une tâche
privée est marqué privé. 
Un agent connecté du dehors ([connected-agents.md](connected-agents.md)) n'a
ces outils que si l'utilisateur les lui ouvre (réglage Profile de la
connexion, éteint par défaut). Un champ sur `never` lui reste fermé aussi, ce
qu'il lit est privé, et chaque changement demande l'accord de l'utilisateur,
sauf s'il a éteint « Check what it writes about you » pour cet agent.

## Ce que Hubio reçoit

Réglé champ par champ :

| `access` | Hubio |
|---|---|
| `always` | reçoit la valeur au début de chaque demande |
| `when_needed` | sait que le champ est rempli, et lit la valeur avec `profile_read` quand une demande en a besoin |
| `never` | ne lit pas le champ, ne le change pas, ne sait pas qu'il existe |

Ce qu'il reçoit part au modèle choisi, dans le nuage ou non : d'où
« au besoin » par défaut pour ce qui permet de joindre ou de trouver
quelqu'un. Le rappel de Settings › Memory s'ajoute : avec `confirmed`, un
champ rempli par Hubio n'est lu qu'au besoin ; avec `off`, rien n'est donné
d'office. Une valeur privée rend privée la tâche qui la reçoit. Des choix
d'accès illisibles ferment tous les champs.

## Les apps

Un droit par champ, en lecture seule : `profile:<champ>:read`, déclaré dans
le `hubio.toml` et approuvé par l'utilisateur pour une app générée. Une app
générée ne peut pas demander `profile:*:read`.

```js
import { profile } from "hubio://sdk/hubio.js";
const { first_name, email } = await profile.get(); // null si le champ est vide
```

`profile_get` ne rend que les champs permis. Chaque lecture est auditée (les
noms des champs), une règle « refuser » de l'utilisateur l'emporte, et
Settings › Profile montre sous chaque champ les apps qui le lisent. Une app
qui lit un champ peut le recopier ailleurs (un fichier, l'index de
recherche) si elle a aussi ce droit : « jamais » ne vaut que pour ce que
Hubio lit dans le profil.

## L'OS

Le Home salue par `nickname`, sinon `first_name` (`user_name` de
`get_home_layout`) ; les deux vides, il dit seulement « Hello ».

## Les formulaires Web

Hubio remplit le formulaire d'une page avec ces champs : il propose sous
le champ, on clique (ou il le fait seul sur les sites choisis). Le réglage est ici, dans
Settings › Profile › Web forms ; le fonctionnement et les limites sont dans
[web.md](web.md#remplir-un-formulaire-avec-le-profil).

## Pas encore

- Le texte de `memory.db` est en clair, comme celui des souvenirs.
- La demande où l'utilisateur dit son numéro reste dans la conversation et
  dans l'audit (`task_created`), comme toute demande.
- Des champs ajoutés par l'utilisateur ou par une app.

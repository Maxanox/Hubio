# Documents : lire et modifier par blocs

Un agent modifie un document Markdown existant (une note de
`~/Documents/Notes`, un `.md` ou un `.txt` qu'il a le droit d'écrire) sans
le réécrire en entier. Décision 49. Code : `crates/hubio-tools/src/doc.rs`.

## Les deux outils

| Outil | Ce qu'il fait | Droit |
|---|---|---|
| `doc_read` | rend le document en blocs, chacun précédé de `<!-- id -->` ; `view: "outline"` rend une ligne par bloc (id, genre, premiers mots) ; `from` reprend la lecture d'un long document | `fs:<chemin>:read` |
| `doc_edit` | applique une liste d'opérations, tout ou rien | `fs:<chemin>:read` et `fs:<chemin>:write` (le résultat dit quelque chose du contenu : la tâche en prend les étiquettes) |

Opérations de `doc_edit` :

```json
{"path": "~/Documents/Notes/Voyage.md", "edits": [
  {"op": "replace", "id": "b3f2a91", "markdown": "## Budget\n\n900 € en tout."},
  {"op": "insert", "after": "b77c01d", "markdown": "- Acheter un guide"},
  {"op": "insert", "at": "end", "markdown": "Dernière mise à jour : mai."},
  {"op": "delete", "id": "b0e44a2"},
  {"op": "replace_text", "find": "le 3 mai", "with": "le 4 mai"}
]}
```

## Les blocs

Titre, paragraphe, élément de liste (un élément imbriqué est un bloc à
lui), citation, tableau, bloc de code, formule `$$…$$`, filet, en-tête YAML.
Découper puis recoller redonne le fichier à l'octet près. Une écriture ne
change que les blocs visés ; seules les lignes vides qui les touchent
peuvent être réglées (une ligne vide entre deux blocs, aucune entre deux
éléments de liste). Garde-fou : après les opérations, chaque bloc non nommé
doit se retrouver tel quel et dans l'ordre, sinon rien n'est écrit (un bloc
de code laissé ouvert, deux blocs qui fusionneraient). Les fins de ligne
Windows sont gardées.

L'identifiant d'un bloc (`b` + 6 chiffres hexadécimaux, `-2` pour un texte
répété) est l'empreinte de son texte. Il ne survit donc pas à une
modification du bloc, et c'est voulu : il garde l'écriture. Dans un même
appel, les identifiants sont ceux du document d'avant l'appel ; un bloc
changé en reçoit un nouveau (listé dans `written`). Limite connue : pour un
texte répété (`---`, `- [ ]`), le `-2` suit l'ordre d'apparition.

## Ce qui protège l'utilisateur

- **L'utilisateur gagne.** Un bloc qu'il a modifié depuis la lecture de
  l'agent a un autre identifiant : l'opération est refusée, rien n'est
  écrit, l'agent relit et refait son changement sur ce qui est là. Ce
  qu'il a changé ailleurs reste, puisque seuls les blocs visés bougent.
- **Relecture juste avant l'écriture** : si le fichier a changé pendant
  l'appel, rien n'est écrit.
- **Défaisable.** Le contenu d'avant est gardé dans
  `~/.hubio/versions/edits/<empreinte>.md`. L'entrée d'annulation
  (`revert`) ne remet ce contenu que si le fichier est encore tel que
  l'agent l'a laissé : un changement de l'utilisateur après l'agent n'est
  jamais écrasé, ni par le bouton « Undo changes » ni par `changes_undo`.
- Un document modifié par une tâche hérite de ses étiquettes, comme un
  fichier qu'elle écrit.
- Pas dans `~/.hubio`, pas plus d'1 Mo, seulement `.md`, `.markdown`,
  `.txt`.

## Qui s'en sert

L'agent généraliste (« ajoute une section à ma fiche », « corrige la
date ») et l'agent Notes de dossier (il met à jour sa note au lieu d'en
écrire une deuxième). Un agent les voit s'il déclare des droits de
fichiers en lecture ou en écriture et les nomme dans `[agent] tools`.

## Suite

Une base de blocs dans le cœur, avec des identifiants stables d'une
version à l'autre, pour l'app Docs : commentaires adressés à Hubio,
sections « en attente » que l'agent remplit sous les yeux de
l'utilisateur, changements des agents surlignés, `#` dans le chat pour
citer un document. Les outils gardent la même forme.

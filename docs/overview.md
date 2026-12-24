# La vue d'ensemble composée

La première page d'un hub, faite par Hubio (branche `claude/hubio-lab`,
24 décembre 2026). Demande de Maxence : elle doit toujours être pertinente ;
rien de vide ni d'inutile, et Hubio prend l'initiative.

![Quatre hubs composés par Hubio](lab/four-hubs.webp)

## Qui fait quoi

| | Rôle |
|---|---|
| Le cœur, sans modèle (`insight.rs`) | Comprend les docs et les tableaux du hub : étapes, délais, promesses, budget, réponses, retards, devis, chiffre suivi |
| Le cœur (`board.rs`) | En fait des **tuiles** notées. Ce qui est vide, passé ou inutile n'en a pas |
| L'agent `org.hubio.overview` | Écrit le brief, choisit et range les tuiles, dessine deux ou trois widgets au plus |
| L'interface (`ui/src/lib/components/hub/`) | Dessine le tout, avec les chiffres du moment |

Sans modèle, ou quota épuisé, la page reste bonne : les tuiles et leur ordre
viennent du cœur.

## Ce que le cœur comprend

| Dans le hub | Tuile |
|---|---|
| Une liste à cocher | Ce qui vient, ce qui est en retard (délais comptés depuis la date du hub : « Two weeks before »). On coche sur place |
| Une date | Les jours qui restent, et ce que les docs promettent d'ici là (« Send her two ideas before 29 December »), avec un rappel possible |
| Un budget | Dépensé, limite, dépassement |
| Un tableau avec un état ou des réponses | Ce qui est en retard d'abord, avec son montant ; sinon qui n'a pas répondu |
| Des devis ou des offres | Les prix côte à côte, face au budget qu'un doc donne |
| Un chiffre noté jour après jour | Le dernier, et son évolution |
| Threads, pages Web, fichiers | Seulement s'il y a quelque chose à y voir |

Il se tait quand il n'est pas sûr. Deux monnaies dans une colonne ne
s'additionnent pas ; un montant manquant supprime la somme ; des jours qu'on ne
sait pas ranger ne donnent pas d'évolution ; « Paid late » est payé.
Une ligne encore ouverte dont l'échéance est passée devient « Past due ».

## Ce que Hubio écrit

- **Les chiffres sont des jetons** (`{days}`, `{steps.left}`,
  `{answers.late_amount}`) : le cœur met la valeur du moment. Ce qui change
  aussi en mots a le sien : `{answers.first}`, `{answers.first_why}`,
  `{steps.next}`.
- **Un widget doit dire ce qu'aucune tuile ne dit.** Le cœur refuse celui qui
  répète une tuile, et dit pourquoi.
- **Le thème `auto`** est la couleur du hub. Un modèle recopie la couleur de
  l'exemple qu'on lui montre : tous les hubs devenaient roses.
- **Il regarde avant de finir.** L'interface dessine chaque widget hors de vue ;
  la réponse d'`overview_set` dit ce qui est coupé ou illisible, avec l'image
  si le modèle voit. Il peut corriger une fois. 40 secondes au plus en tout.

## Quand

À l'ouverture d'un hub dont le contenu a changé, à 10 minutes d'écart au moins,
30 fois par jour au plus ; plus tôt quand ce qui est écrit n'est plus vrai.
« Compose it again » n'attend pas. Quota du modèle atteint : pause, puis reprise.

## Ce qui reste à l'utilisateur

Annuler, masquer une tuile (elle ne revient pas), ranger soi-même avec
« Arrange » (Hubio n'écrit alors que son brief), tout couper dans Settings.

## Vie privée

Le contenu ne va au modèle que s'il peut y aller sans question ; sinon Hubio
compose à partir des noms seuls. Les mots d'un fichier venu de dehors n'y vont
jamais, ni par une tuile, ni par un jeton, ni par une unité de mesure.

## Le Home

Le même calcul lui donne un regard sur chaque hub (`hub_glances`, 60 hubs au
plus) : ce qui est en retard passe devant, puis ce qui est proche. Le brief du
Home part de là, et montre les deux semaines qui viennent.

## Limites

- Les tableaux sont compris par les titres de leurs colonnes, en français et en
  anglais. Un tableau sans titres clairs est donné à lire à Hubio, tel quel.
- Le brief est en anglais, la langue de l'OS, même pour un hub en français.
- Essayé avec Gemini Flash-Lite seulement.

## Its language

Hubio writes the brief and its widgets in the language of your profile
(Settings › Profile › Language), English while it is empty or kept from
Hubio. The names the system gives to things stay in English. The Home follows
the same rule.

## An agent you connected

Claude, or another agent connected from [outside](connected-agents.md), can
compose the overview too, when you ask it: `overview_get` and `overview_set`
with the `hub` to compose, and the same guide as Hubio's own agent. Its widgets
are yours to hide; Hubio's later passes leave them.

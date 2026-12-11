# Paquets du registre de démonstration

`scripts/demo.sh` crée un registre signé local (`$demo/registry`, clés dans
`$demo/registry-keys`) et y publie ces composants, puis lance `hubio-stored`
sur ce dossier : la page Store les propose, signatures vérifiées par le cœur.

- `org.hubio.weekly-review` : un agent publié par le registre lui-même ;
- `org.atelier.focus-timer` : une app publiée par un éditeur, « Atelier
  Exemple », à qui le registre confie les identifiants `org.atelier.*`.

Le résumé affiché par le Store est dans `store-summary.txt` (il va dans les
métadonnées signées, pas dans le paquet). Changer un composant ici : monter
sa version, la démo publie la nouvelle au lancement suivant.

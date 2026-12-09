# Shell isolé des agents

Un agent Hubio n'a ni fichier ni réseau : il demande au cœur d'appeler des
outils. Certaines tâches veulent pourtant un vrai shell (calculer sur un CSV,
lancer un script Python, convertir un fichier). Le shell isolé le donne sans
rien lâcher du modèle de sécurité : chaque tâche a un **dossier de travail**,
vu comme `/work` dans un bac à sable sans réseau ni accès aux données de
l'utilisateur. Rien n'en sort sans passer par le cœur.

## Les trois outils

| Outil | Effet | Capabilities exigées | Étiquettes |
|---|---|---|---|
| `shell_exec(command, timeout_secs?)` | lance `sh -c` dans `/work` (60 s par défaut, 600 au plus) | `shell:sandbox:run` | la sortie hérite de celles de la tâche |
| `shell_import(from, to?)` | copie un fichier de `~` dans `/work` | `fs:<from>:read` + `shell:sandbox:run` | celles du fichier passent sur la tâche (comme `fs_read`) |
| `shell_export(from, to)` | copie un fichier de `/work` vers `~`, sans écraser, annulable | `fs:<to>:write` + `shell:sandbox:run` | le fichier créé hérite de celles de la tâche (comme `fs_write`) |

Un agent les voit s'il déclare `shell:sandbox:run` dans son `hubio.toml` (et,
pour un agent déclaratif, s'ils sont dans `[agent] tools`) :

```toml
capabilities = ["fs:~/Documents:read", "fs:~/Documents/Analyses:write", "shell:sandbox:run", "model:local:invoke"]

[agent]
tools = ["shell_import", "shell_exec", "shell_export"]
```

## Politique

- `shell:sandbox:run` suit la politique ordinaire : **« demander » par défaut**
  (action inconnue). Pour tout accepter sans question, une règle suffit :

  ```toml
  [[rule]]
  capability = "shell:sandbox:run"
  decision = "allow"
  ```

- Chaque appel compte une action du budget de la tâche ; le délai, la mémoire
  (1 Gio), le nombre de processus (256) et le CPU (2 cœurs) bornent le reste.
- **Étiquettes** : l'action est `run`, pas `exec`. La règle 3 (tâche
  `untrusted` : `exec` refusé) ne s'applique donc pas : une commande dans le
  bac à sable ne peut rien toucher hors de `/work`. La règle 2 s'applique :
  dans une tâche non fiable, chaque commande redevient « demander ». La sortie
  ne passe que par `shell_export`, une écriture ordinaire, avec ses règles et
  son annulation.

## Le bac à sable

Crate `hubio-agent-sandbox`. Deux moteurs :

- **`hubio-agent-sandboxd`** (image système) : service root séparé, qui ne sert que le
  compte `hubiod` (`SO_PEERCRED`). Pour chaque commande, il crée une unité
  systemd transitoire (`systemd-run --wait`, la sortie passant par des fichiers que la commande ne voit pas) sous le compte
  `hubio-agent-sandbox`, avec des propriétés **fixées dans le code** : rien ne vient
  du cœur sauf la commande, la tâche et le délai. Le cœur reste sans
  privilège ; compromis, il peut lancer des bacs à sable, rien d'autre.
- **`bwrap`** (développement) : bubblewrap, sans privilège, dans le processus
  du cœur (`hubiod --sandbox bwrap --workspaces DOSSIER`).

Ce que voit une commande (moteur systemd) :

| | |
|---|---|
| Fichiers | `/work` (son dossier de travail) en écriture ; le système en lecture seule (`ProtectSystem=strict`) ; `/home`, `/root`, `/var`, `/run`, `/srv`, `/mnt`, `/opt` vides ; `/tmp` privé |
| Réseau | `PrivateNetwork=yes` (seulement `lo`), `IPAddressDeny=any`, sockets Unix seulement |
| Processus | `ProtectProc=invisible`, pas de capabilities, `NoNewPrivileges`, pas de setuid, pas d'espaces de noms, filtre `@system-service` |
| Durée | `RuntimeMaxSec` = le délai ; tout ce qui reste en arrière-plan meurt avec l'unité |

Au démarrage, `hubio-agent-sandboxd` lance une commande de test (écriture dans
`/work`, une seule interface réseau, données de Hubio et dossiers personnels
invisibles) et refuse de servir si l'isolation n'est pas conforme ; la CI
« Image système » vérifie qu'il l'a écrit dans la console.

Les dossiers de travail sont dans `/var/lib/hubio-agent-sandbox/<tâche>` (groupe
`hubio-agent-sandbox`, que le cœur partage, setgid), nettoyés après 7 jours sans
usage (`tmpfiles.d`). Le cœur les ouvre avec `cap-std` : un lien symbolique
posé par une commande ne mène nulle part ailleurs.

## Suite possible

- Une image OCI (podman) comme système de fichiers du bac à sable, pour
  offrir des outils que l'image Hubio n'a pas (Python scientifique, etc.)
  sans les installer dans le système.
- Un réseau filtré sur demande (miroir de paquets), derrière une capability
  `net:` à part, avec la règle 4 des étiquettes.
- Effacer le dossier de travail à la fin de la tâche plutôt qu'après 7 jours.

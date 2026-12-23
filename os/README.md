# Image système

Fedora en mode image (bootc), épinglée sur Fedora 45. Seul ce dossier connaît
Fedora.

- `Containerfile` : compile les binaires Hubio, puis les pose sur
  `quay.io/fedora/fedora-bootc:45`, sans environnement de bureau : le
  compositeur Hubio affiche le shell (voir `docs/compositeur.md`).
- `files/` : unités systemd et comptes. `hubiod.service` est activé ;
  `hubio-shell.service` lance le shell plein écran dans le compositeur Hubio
  (`hubio-compositor --backend drm`) sur tty1, à la place
  de l'écran de connexion. Chaque agent tourne dans son unité
  `hubio-agent@<id>.service` (gabarit), lancée par `hubio-agent-run` ; le
  cœur l'identifie par cette unité (SO_PEERCRED). L'agent de rangement
  (`hubio-agent@org.hubio.file-sorter.service`) n'a accès à aucun fichier :
  le cœur exécute ses outils dans la racine des données
  (`/var/lib/hubio/home`, un dossier de démonstration rempli au premier
  démarrage).
- Modèles : `hubio-modeld.service` est le seul service qui parle aux modèles
  (`/etc/hubio/models.toml`) ; le cœur, sans réseau, lui relaie les appels
  des agents. Le moteur local est `llama-server`, dans son image OCI
  (`files/usr/share/containers/systemd/hubio-llama.container`, sans réseau,
  socket joignable par `hubio-modeld` seulement). Il ne démarre que si un
  modèle est installé (par défaut, provisoirement : Gemma 4 E2B en Q4_K_M,
  voir `docs/banc.md`) : copier le fichier GGUF en
  `/var/lib/hubio-models/default.gguf` puis
  `systemctl start hubio-llama` (l'image est téléchargée au premier
  démarrage).
- `build.sh` : construit l'image puis un disque qcow2 avec `bootc install
  to-disk`, comme la CI (bootc-image-builder échoue sur Ubuntu et WSL). Il faut
  podman et `sudo`. Votre clé SSH publique (`~/.ssh/id_ed25519.pub`) ouvre le
  compte `root`. Le disque est en XFS, sauf sous WSL2 et sur un noyau sans XFS
  où il est en ext4 ; `HUBIO_FS=ext4` (ou `xfs`) force le choix.
- `build-bins.sh` : compile les binaires dans un Fedora 45. La CI le lance
  avec un cache Cargo puis construit l'image avec `--build-arg
  HUBIO_BIN=prebuilt` (binaires pris dans `prebuilt/`) : Servo n'est compilé en
  entier que la première fois ou quand `Cargo.lock` change.
- `signing-key.sh`, `publish.sh` : la signature et la publication de l'image par
  la CI (canaux `dev` et `stable`), voir `docs/mises-a-jour.md`.
- `run-qemu.sh` : démarre le disque (UEFI, KVM si disponible, SSH sur le port
  2222). Marche aussi sous WSL2 ; sans GL par défaut (le GL de WSLg échoue),
  `HUBIO_QEMU_GL=1` pour le forcer. Sans KVM, le démarrage prend plusieurs minutes.
- `ci-boot.sh` : démarre le disque sans écran, vérifie sur la console série que
  le cœur et le shell démarrent et que le cœur identifie l'agent par son unité
  (usurpation et `resolve` refusés), que `hubio-modeld` démarre, et capture
  l'écran. La CI « Image système »
  (`.github/workflows/os.yml`) enchaîne construction, disque et démarrage.

Sous Ubuntu ou WSL2 :

```sh
sudo apt install podman qemu-system-x86 qemu-utils ovmf
os/build.sh
os/run-qemu.sh
ssh -p 2222 root@localhost
systemctl status hubiod
```

Si bootc bloque plus de deux jours, le repli prévu est Debian + mkosi.

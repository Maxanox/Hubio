# Image système

Fedora en mode image (bootc), épinglée sur Fedora 45. Seul ce dossier connaît
Fedora.

- `Containerfile` : compile les binaires Hubio, puis les pose sur
  `quay.io/fedora/fedora-bootc:45`, sans environnement de bureau : le
  compositeur Hubio affiche le shell (voir `docs/compositeur.md`).
- `files/` : unités systemd et comptes. `hubiod.service` est activé ;
  `hubio-shell.service` lance le shell plein écran dans le compositeur Hubio
  (`hubio-compositor --backend drm`) sur tty1, à la place
  de l'écran de connexion. `hubio-file-sorter.service` lance l'agent de
  rangement sur un dossier de démonstration
  (`/var/lib/hubio-file-sorter/home`, rempli au premier démarrage).
- `build.sh` : construit l'image puis un disque qcow2 avec bootc-image-builder
  (podman rootful nécessaire). Votre clé SSH publique est ajoutée au compte
  `admin`.
- `build-bins.sh` : compile les binaires dans un Fedora 45. La CI le lance
  avec un cache Cargo puis construit l'image avec `--build-arg
  HUBIO_BIN=prebuilt` (binaires pris dans `prebuilt/`) : Servo n'est compilé en
  entier que la première fois ou quand `Cargo.lock` change.
- `run-qemu.sh` : démarre le disque (UEFI, SSH sur le port 2222).
- `ci-boot.sh` : démarre le disque sans écran, vérifie sur la console série que
  le cœur et le shell démarrent, et capture l'écran. La CI « Image système »
  (`.github/workflows/os.yml`) enchaîne construction, disque et démarrage.

```sh
os/build.sh
os/run-qemu.sh
ssh -p 2222 admin@localhost
systemctl status hubiod
```

Si bootc bloque plus de deux jours, le repli prévu est Debian + mkosi.

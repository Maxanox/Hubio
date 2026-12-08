# Image système

Fedora en mode image (bootc), épinglée sur Fedora 45. Seul ce dossier connaît
Fedora.

- `Containerfile` : compile les binaires Hubio, puis les pose sur
  `quay.io/fedora/fedora-bootc:45` avec cage (pas d'environnement de bureau).
- `files/` : unités systemd et comptes. `hubiod.service` est activé ;
  `hubio-shell.service` (le shell plein écran sous cage) attend que le moteur
  Servo tourne.
- `build.sh` : construit l'image puis un disque qcow2 avec bootc-image-builder
  (podman rootful nécessaire). Votre clé SSH publique est ajoutée au compte
  `admin`.
- `run-qemu.sh` : démarre le disque (UEFI, SSH sur le port 2222).

```sh
os/build.sh
os/run-qemu.sh
ssh -p 2222 admin@localhost
systemctl status hubiod
```

Si bootc bloque plus de deux jours, le repli prévu est Debian + mkosi.

# Le menu de l'ordinateur

À droite de la barre, l'icône du réseau (et de la batterie) ouvre un menu qui
réunit ce qu'on règle dix fois par jour, sans passer par Settings. Super+K y
mène aussi (« This computer », « Wi-Fi », « volume », « éteindre »).

- **Tuiles** : le Wi-Fi (ou la connexion du moment), Calm, clair ou sombre.
- **Son et luminosité** : deux curseurs. Les touches du clavier (volume,
  muet, luminosité) font la même chose et Pulse montre le niveau.
- **Wi-Fi** : les réseaux autour, un par nom ; rejoindre, avec le mot de passe
  s'il n'est pas connu ; éteindre et rallumer.
- **Ce que fait la machine** : le processeur (courbe des deux dernières
  minutes), la mémoire, le disque, et « What uses the most ».
- **Sleep, Restart, Shut down** : les deux derniers demandent un second appui.

**Ce que la machine n'a pas n'est pas montré** : pas de curseur qui ne règle
rien. Dans la démo sous WSL, il n'y a donc ni luminosité, ni Wi-Fi, ni arrêt.

## Comment

`crates/hubio-shell/src/machine.rs`, appelé par `hubio://shell/machine…`, que
seul l'accueil peut demander : ni une app, ni un agent. Chaque appel a son fil
(rejoindre un réseau prend du temps, l'interface n'attend pas).

| Quoi | Par |
| --- | --- |
| Son | `wpctl` (PipeWire) |
| Luminosité | `/sys/class/backlight`, écrite par logind (`SetBrightness`), jamais sous 5 % |
| Wi-Fi | `nmcli` ; le mot de passe passe par son entrée, jamais par ses arguments (que tout programme peut lire) ; connexion privée à la session |
| Charge | `/proc` et `statvfs` ; la mémoire comptée est celle qui n'est pas partagée |
| Veille, arrêt | `systemctl`, seulement si l'unité du shell dit `HUBIO_OWN_MACHINE=1` (l'image système) : la démo ne peut pas éteindre l'ordinateur de quelqu'un |

L'interface : `ui/src/lib/machine.svelte.ts` et
`ui/src/lib/components/bar/MachineMenu.svelte` (elle ne lit la machine que
menu ouvert).

## Ce qui reste

- Essayé avec de faux `wpctl` et `nmcli` et la vraie lecture de `/proc` :
  **pas encore sur une vraie machine** (carte Wi-Fi, écran, veille), ni l'image
  construite avec ses nouveaux paquets.
- Les touches de volume pendant qu'une app Linux est devant (un jeu) : le
  compositeur les donne à l'app.
- Verrouiller l'écran, Bluetooth, choix de la sortie du son, disposition du
  clavier.

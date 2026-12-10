// Les couleurs des icônes de l'accueil, en rgb() : Servo dessine un SVG sans la
// cascade CSS de la page, une icône reçoit donc sa couleur à la création.
// Mêmes valeurs que les jetons --hb-* de app.css.

export const ink = {
	text: 'rgb(236, 237, 241)',
	muted: 'rgb(160, 163, 175)',
	faint: 'rgb(112, 115, 128)',
	accent: 'rgb(142, 150, 255)',
	warn: 'rgb(238, 184, 92)',
	ok: 'rgb(112, 208, 150)',
	danger: 'rgb(240, 128, 128)',
	onLight: 'rgb(19, 20, 26)'
} as const;

/** Les teintes des icônes d'apps et d'agents : douces, de même clarté. */
export const tints: readonly [number, number, number][] = [
	[142, 150, 255],
	[110, 190, 245],
	[104, 205, 180],
	[232, 180, 100],
	[236, 140, 178],
	[180, 150, 245],
	[240, 150, 115],
	[140, 200, 120]
];

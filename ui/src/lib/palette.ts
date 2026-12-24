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

/** Le thème de widget (ui/theme/widget-themes.json) proche de chaque teinte :
 *  toujours un fond profond, où l'icône claire se lit. */
const THEME_OF_TINT = ['indigo', 'cobalt', 'lagoon', 'ink', 'berry', 'plum', 'ember', 'forest'] as const;

function tintIndex(id: string, seed: number): number {
	let h = seed;
	for (const c of id) h = (h * 31 + c.charCodeAt(0)) >>> 0;
	return h % tints.length;
}

/** La teinte d'une app ou d'un agent, tirée de son identifiant : la même
 *  d'un démarrage à l'autre, pour son icône et pour son widget. */
export const appTint = (id: string) => tints[tintIndex(id, 0)];
export const appTheme = (id: string) => THEME_OF_TINT[tintIndex(id, 0)];
/** La teinte et le thème d'un hub, de la même façon. */
export const hubTint = (id: string) => tints[tintIndex(id, 7)];
export const hubTheme = (id: string) => THEME_OF_TINT[tintIndex(id, 7)];

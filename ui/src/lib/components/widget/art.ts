// Les illustrations de la brique `art` et les décors de carte (`scene`).
// Dessinées ici, à plat, en 2 ou 3 tons, dans un cadre de 100 × 100 : le
// widget ne donne qu'un nom et, pour certaines, un niveau. Du SVG constant,
// sans rien de l'extérieur (Svelte peut donc le poser tel quel).
// À garder égal à `ART` et `SCENES` de crates/hubio-core/src/widget.rs.

import type { Look } from './widget.js';

type Draw = (level: number) => string;

const f = (n: number) => n.toFixed(2);
/** Un hasard toujours le même, de 0 à 1. */
const noise = (i: number) => {
	const v = Math.sin((i + 1) * 12.9898) * 43758.5453;
	return v - Math.floor(v);
};
const cloud = (x: number, y: number, s: number, fill: string) =>
	`<g transform="translate(${x} ${y}) scale(${s})"><path d="M22 60 A17 17 0 0 1 20 26 A24 24 0 0 1 65 20 A20 20 0 0 1 76 60 Z" fill="${fill}"/></g>`;
const sunRays = (cx: number, cy: number, from: number, to: number, width: number, color: string) =>
	Array.from({ length: 8 }, (_, i) => {
		const a = (i * Math.PI) / 4;
		return `<line x1="${f(cx + Math.cos(a) * from)}" y1="${f(cy + Math.sin(a) * from)}" x2="${f(cx + Math.cos(a) * to)}" y2="${f(cy + Math.sin(a) * to)}" stroke="${color}" stroke-width="${width}" stroke-linecap="round"/>`;
	}).join('');
const drops = (points: [number, number][], color: string) =>
	points.map(([x, y]) => `<line x1="${x}" y1="${y}" x2="${x - 5}" y2="${y + 14}" stroke="${color}" stroke-width="5" stroke-linecap="round"/>`).join('');

const ART: Record<string, Draw> = {
	ball: () =>
		`<circle cx="50" cy="50" r="42" fill="#ff8a3d"/><path d="M8 50 H92 M50 8 V92 M20 20 Q44 50 20 80 M80 20 Q56 50 80 80" fill="none" stroke="#5a2208" stroke-width="4"/>`,
	balloons: () =>
		`<path d="M30 52 Q38 74 50 96 M70 46 Q64 74 50 96 M50 36 V96" fill="none" stroke="#ffffff" stroke-opacity="0.6" stroke-width="2"/><ellipse cx="28" cy="34" rx="17" ry="21" fill="#ff6b81"/><ellipse cx="72" cy="30" rx="17" ry="21" fill="#4fc3ff"/><ellipse cx="50" cy="24" rx="18" ry="22" fill="#ffd23f"/><ellipse cx="44" cy="16" rx="4" ry="6" fill="#fff3bf"/>`,
	battery: (v) =>
		`<rect x="6" y="26" width="80" height="48" rx="13" fill="none" stroke="#ffffff" stroke-width="5"/><rect x="89" y="41" width="7" height="18" rx="3.5" fill="#ffffff"/><rect x="14" y="34" width="${f(Math.max(6, 64 * v))}" height="32" rx="${v < 0.12 ? 3 : 7}" fill="${v < 0.2 ? '#ff7a6b' : '#5ee08a'}"/>`,
	bike: () =>
		`<g fill="none" stroke-linecap="round" stroke-linejoin="round"><circle cx="24" cy="64" r="18" stroke="#ffffff" stroke-width="5"/><circle cx="76" cy="64" r="18" stroke="#ffffff" stroke-width="5"/><path d="M24 64 L38 36 H66 L48 64 Z M38 36 L48 64 M66 36 L76 64 M66 36 L63 25 H72" stroke="#ff7a59" stroke-width="5"/><path d="M31 32 H44" stroke="#ffffff" stroke-width="6"/></g>`,
	book: () =>
		`<path d="M50 26 Q32 14 8 20 V78 Q32 72 50 84 Z" fill="#fff6e2"/><path d="M50 26 Q68 14 92 20 V78 Q68 72 50 84 Z" fill="#f1dfbd"/><path d="M18 34 Q30 32 41 38 M18 46 Q30 44 41 50 M18 58 Q30 56 41 62" fill="none" stroke="#c9ab74" stroke-width="3.5" stroke-linecap="round"/><path d="M68 17 H80 V52 L74 46 L68 52 Z" fill="#e4483b"/>`,
	bread: () =>
		`<path d="M14 40 C4 16 40 12 50 14 C60 12 96 16 86 40 V78 Q86 84 80 84 H20 Q14 84 14 78 Z" fill="#c77a35"/><path d="M22 42 C14 24 42 20 50 22 C58 20 86 24 78 42 V76 H22 Z" fill="#ffdfa6"/>`,
	cake: () =>
		`<rect x="12" y="50" width="76" height="36" rx="7" fill="#ff8fb1"/><path d="M12 58 V56 Q12 48 20 48 H80 Q88 48 88 56 V60 Q82 70 75 60 Q68 74 60 60 Q50 72 42 60 Q34 72 27 60 Q18 70 12 60 Z" fill="#fff4f7"/><path d="M30 28 V48 M50 28 V48 M70 28 V48" stroke="#7fd6ff" stroke-width="6" stroke-linecap="round"/><path d="M30 11 Q37 20 30 24 Q23 20 30 11 Z M50 11 Q57 20 50 24 Q43 20 50 11 Z M70 11 Q77 20 70 24 Q63 20 70 11 Z" fill="#ffd23f"/><rect x="5" y="84" width="90" height="7" rx="3.5" fill="#ffffff"/>`,
	calendar: () =>
		`<rect x="12" y="16" width="76" height="74" rx="14" fill="#ffffff"/><path d="M12 40 V30 Q12 16 26 16 H74 Q88 16 88 30 V40 Z" fill="#f2503f"/><path d="M32 8 V24 M68 8 V24" stroke="#ffffff" stroke-width="7" stroke-linecap="round"/><g fill="#c9ccd6"><rect x="24" y="50" width="12" height="11" rx="3"/><rect x="44" y="50" width="12" height="11" rx="3"/><rect x="64" y="50" width="12" height="11" rx="3"/><rect x="24" y="68" width="12" height="11" rx="3"/><rect x="64" y="68" width="12" height="11" rx="3"/></g><rect x="44" y="68" width="12" height="11" rx="3" fill="#f2503f"/>`,
	cat: () =>
		`<path d="M18 46 L20 12 L40 26 H60 L80 12 L82 46 Q84 86 50 88 Q16 86 18 46 Z" fill="#ffb257"/><path d="M26 22 L27 36 L36 29 Z M74 22 L73 36 L64 29 Z" fill="#ff8f7a"/><circle cx="36" cy="50" r="5.5" fill="#2b1a10"/><circle cx="64" cy="50" r="5.5" fill="#2b1a10"/><path d="M45 60 H55 L50 66 Z" fill="#e4575c"/><path d="M50 66 Q44 75 38 70 M50 66 Q56 75 62 70" fill="none" stroke="#2b1a10" stroke-width="3" stroke-linecap="round"/><path d="M8 56 L24 59 M8 68 L24 66 M92 56 L76 59 M92 68 L76 66" stroke="#fff1dd" stroke-width="3" stroke-linecap="round"/>`,
	cloud: () => cloud(22, 8, 0.8, '#b9cdec') + cloud(2, 24, 1, '#ffffff'),
	'cloud-sun': () =>
		sunRays(62, 38, 26, 32, 5, '#ffd23f') + `<circle cx="62" cy="38" r="20" fill="#ffd23f"/>` + cloud(-2, 32, 0.98, '#ffffff'),
	coins: (v) => {
		const n = Math.max(1, Math.round(v * 6));
		return Array.from({ length: n }, (_, i) => {
			const y = 82 - i * 12;
			const x = 50 + (i % 2 ? 3 : -2);
			return `<path d="M${x - 32} ${y - 6} V${y} A32 10 0 0 0 ${x + 32} ${y} V${y - 6} Z" fill="#d9922a"/><ellipse cx="${x}" cy="${y - 6}" rx="32" ry="10" fill="#ffcf4d"/><ellipse cx="${x}" cy="${y - 6}" rx="21" ry="6" fill="#f0b233"/>`;
		}).join('');
	},
	dumbbell: () =>
		`<g transform="rotate(-28 50 50)"><rect x="24" y="44" width="52" height="12" fill="#dfe4ee"/><rect x="14" y="24" width="15" height="52" rx="6" fill="#ff6a3d"/><rect x="71" y="24" width="15" height="52" rx="6" fill="#ff6a3d"/><rect x="4" y="34" width="11" height="32" rx="5" fill="#ffb347"/><rect x="85" y="34" width="11" height="32" rx="5" fill="#ffb347"/></g>`,
	flame: () =>
		`<path d="M52 4 C58 24 84 34 84 62 C84 82 69 96 50 96 C31 96 16 82 16 62 C16 46 26 38 30 26 C38 30 41 36 41 42 C50 34 54 20 52 4 Z" fill="#ff7a2f"/><path d="M51 44 C55 56 68 60 68 74 C68 87 60 94 50 94 C40 94 32 87 32 75 C32 66 38 62 40 55 C45 57 46 60 46 63 C50 59 52 52 51 44 Z" fill="#ffd34d"/>`,
	gift: () =>
		`<rect x="14" y="44" width="72" height="46" rx="7" fill="#7b5cff"/><rect x="8" y="30" width="84" height="20" rx="6" fill="#9a82ff"/><rect x="42" y="30" width="16" height="60" fill="#ffd23f"/><path d="M50 30 C40 6 16 12 24 25 C28 31 42 30 50 30 C58 30 72 31 76 25 C84 12 60 6 50 30 Z" fill="none" stroke="#ffd23f" stroke-width="7" stroke-linejoin="round"/>`,
	glass: (v) => {
		const y = 86 - v * 68;
		const x = (at: number) => 18 + ((at - 10) / 80) * 9;
		const l = x(y);
		const water =
			v <= 0
				? ''
				: `<path d="M${f(l + 3)} ${f(y)} Q${f(l + 18)} ${f(y - 5)} 50 ${f(y)} T${f(97 - l)} ${f(y)} L73 86 Q72.5 88 70 88 H30 Q27.5 88 27 86 Z" fill="#35b6ff"/><path d="M${f(l + 3)} ${f(y)} Q${f(l + 18)} ${f(y - 5)} 50 ${f(y)} T${f(97 - l)} ${f(y)} L${f(96.5 - l)} ${f(Math.min(86, y + 7))} H${f(l + 3.5)} Z" fill="#8fdcff"/>`;
		return `<path d="M18 10 H82 L74 86 Q73.5 92 68 92 H32 Q26.5 92 26 86 Z" fill="#ffffff" fill-opacity="0.16"/>${water}<path d="M18 10 L26 86 Q26.5 92 32 92 H68 Q73.5 92 74 86 L82 10" fill="none" stroke="#ffffff" stroke-width="4.5" stroke-linecap="round" stroke-linejoin="round"/>`;
	},
	heart: () =>
		`<path d="M50 90 C10 62 4 44 8 30 C14 10 40 8 50 28 C60 8 86 10 92 30 C96 44 90 62 50 90 Z" fill="#ff4f6d"/><path d="M22 36 C23 26 30 22 36 23" fill="none" stroke="#ffb3c0" stroke-width="6" stroke-linecap="round"/>`,
	house: () =>
		`<rect x="66" y="14" width="11" height="24" fill="#b8492f"/><rect x="18" y="42" width="64" height="48" rx="4" fill="#fff0d9"/><path d="M50 8 L94 48 H6 Z" fill="#e2603f" stroke="#e2603f" stroke-width="5" stroke-linejoin="round"/><path d="M42 90 V68 Q42 60 50 60 Q58 60 58 68 V90 Z" fill="#7a4a2b"/><rect x="25" y="56" width="12" height="13" rx="2" fill="#ffc94d"/><rect x="63" y="56" width="12" height="13" rx="2" fill="#ffc94d"/>`,
	leaf: () =>
		`<path d="M12 88 C2 40 34 8 92 10 C94 66 64 98 24 78 Z" fill="#4fd07c"/><path d="M12 92 C28 62 48 42 74 28 M36 58 L38 38 M50 45 L70 52" fill="none" stroke="#137a45" stroke-width="4.5" stroke-linecap="round"/>`,
	moon: (v) => {
		const rx = Math.abs(1 - 2 * v) * 42;
		const lit = v <= 0.01 ? '' : v >= 0.99 ? '<circle cx="50" cy="50" r="42" fill="#fdf0c8"/>' : `<path d="M50 8 A42 42 0 0 1 50 92 A${f(rx)} 42 0 0 ${v < 0.5 ? 0 : 1} 50 8 Z" fill="#fdf0c8"/>`;
		const craters = v > 0.6 ? '<circle cx="64" cy="36" r="7" fill="#e9d79f"/><circle cx="58" cy="66" r="10" fill="#e9d79f"/><circle cx="78" cy="56" r="4" fill="#e9d79f"/>' : '';
		return `<circle cx="50" cy="50" r="42" fill="#ffffff" fill-opacity="0.13"/>${lit}${craters}`;
	},
	mountain: () =>
		`<circle cx="74" cy="26" r="13" fill="#ffd23f"/><path d="M2 88 L38 26 L62 66 L72 52 L98 88 Z" fill="#5f79c9"/><path d="M38 26 L62 66 L72 88 H38 Z" fill="#4a61ab"/><path d="M38 26 L51 48 L43 45 L37 52 L31 45 L26 47 Z" fill="#ffffff"/>`,
	mug: (v) => {
		const y = 84 - v * 48;
		return `<path d="M74 44 H80 Q94 44 94 57 Q94 71 78 71 H72" fill="none" stroke="#ffffff" stroke-width="7"/><path d="M12 32 H76 V76 Q76 90 62 90 H26 Q12 90 12 76 Z" fill="#ffffff"/><path d="M18 ${f(y)} H70 V76 Q70 84 62 84 H26 Q18 84 18 76 Z" fill="#8a4b25"/><path d="M32 22 Q26 15 32 8 M46 22 Q40 15 46 8 M60 22 Q54 15 60 8" fill="none" stroke="#ffffff" stroke-opacity="0.65" stroke-width="4.5" stroke-linecap="round"/>`;
	},
	plane: () =>
		`<g transform="rotate(45 50 50)"><path d="M50 4 Q58 12 58 28 V38 L96 62 V72 L58 60 V80 L70 89 V96 L50 91 L30 96 V89 L42 80 V60 L4 72 V62 L42 38 V28 Q42 12 50 4 Z" fill="#ffffff"/><path d="M50 4 Q58 12 58 28 V38 L96 62 V72 L58 60 V80 L70 89 V96 L50 91 Z" fill="#cfe0fa"/></g>`,
	plant: (v) => {
		const top = 62 - v * 48;
		const leaves = Math.round(v * 4);
		const g = Array.from({ length: leaves }, (_, i) => {
			const y = 56 - i * 11;
			const d = i % 2 ? 1 : -1;
			const w = 30 - i * 3;
			return `<path d="M50 ${y} Q${50 + d * w * 0.4} ${y - 18} ${50 + d * w} ${y - 13} Q${50 + d * w * 0.8} ${y + 2} 50 ${y} Z" fill="${i % 2 ? '#4fd07c' : '#2fae62'}"/>`;
		}).join('');
		return `<path d="M50 66 V${f(top)}" stroke="#2fae62" stroke-width="5" stroke-linecap="round"/>${g}<circle cx="50" cy="${f(top)}" r="${f(4 + v * 4)}" fill="${v >= 0.99 ? '#ff8fb1' : '#7be39d'}"/><path d="M26 66 H74 L68 94 H32 Z" fill="#d9683c"/><rect x="21" y="60" width="58" height="12" rx="4" fill="#ef8050"/>`;
	},
	rain: () => drops([[32, 70], [52, 74], [72, 70]], '#4db8ff') + cloud(16, 2, 0.8, '#a9bddd') + cloud(2, 10, 0.94, '#ffffff'),
	record: () =>
		`<circle cx="50" cy="50" r="44" fill="#15151c"/><circle cx="50" cy="50" r="35" fill="none" stroke="#3a3a47" stroke-width="2"/><circle cx="50" cy="50" r="27" fill="none" stroke="#3a3a47" stroke-width="2"/><circle cx="50" cy="50" r="17" fill="#ff5d73"/><circle cx="50" cy="50" r="4" fill="#ffffff"/><path d="M22 34 A32 32 0 0 1 34 22" fill="none" stroke="#7b7b8c" stroke-width="4" stroke-linecap="round"/>`,
	rocket: () =>
		`<g transform="rotate(38 50 50)"><path d="M50 98 Q38 86 42 74 H58 Q62 86 50 98 Z" fill="#ffb347"/><path d="M34 46 L20 68 V78 L36 70 Z M66 46 L80 68 V78 L64 70 Z" fill="#ff5f57"/><path d="M50 2 Q70 20 68 50 L62 74 H38 L32 50 Q30 20 50 2 Z" fill="#ffffff"/><path d="M50 2 Q61 12 65 27 H35 Q39 12 50 2 Z" fill="#ff5f57"/><circle cx="50" cy="42" r="9" fill="#4db8ff" stroke="#c9d6ea" stroke-width="4"/></g>`,
	route: (v) => {
		const at = (t: number, a: number, b: number, c: number) => (1 - t) * (1 - t) * a + 2 * (1 - t) * t * b + t * t * c;
		const x = at(v, 16, 120, 224);
		const y = at(v, 78, -28, 78);
		const c1x = 16 + (120 - 16) * v;
		const c1y = 78 + (-28 - 78) * v;
		return `<path d="M16 78 Q120 -28 224 78" fill="none" stroke="#ffffff" stroke-opacity="0.45" stroke-width="4" stroke-dasharray="2 10" stroke-linecap="round"/><path d="M16 78 Q${f(c1x)} ${f(c1y)} ${f(x)} ${f(y)}" fill="none" stroke="#ffd23f" stroke-width="5" stroke-linecap="round"/><circle cx="16" cy="78" r="8" fill="#ffd23f"/><circle cx="224" cy="78" r="8" fill="none" stroke="#ffffff" stroke-width="5"/><circle cx="${f(x)}" cy="${f(y)}" r="12" fill="#ffffff"/><circle cx="${f(x)}" cy="${f(y)}" r="5" fill="#1c3f7a"/>`;
	},
	shoe: () =>
		`<path d="M8 34 Q18 42 32 32 L58 56 Q66 62 80 63 Q94 65 94 76 H8 Z" fill="#ff5f57"/><path d="M8 34 Q18 42 32 32 L40 39 Q28 52 8 50 Z" fill="#ffb8a8"/><path d="M6 74 H95 Q95 86 84 86 H14 Q6 86 6 78 Z" fill="#ffffff"/><path d="M42 46 L36 53 M50 53 L44 60 M58 60 L53 66" stroke="#ffffff" stroke-width="4.5" stroke-linecap="round"/>`,
	snow: () =>
		cloud(16, 0, 0.8, '#a9bddd') + cloud(2, 8, 0.94, '#ffffff') + [[28, 78], [50, 84], [72, 78], [40, 94], [62, 95]].map(([x, y]) => `<circle cx="${x}" cy="${y}" r="4.5" fill="#d9f1ff"/>`).join(''),
	storm: () => cloud(16, 0, 0.8, '#7f8fb5') + cloud(2, 8, 0.94, '#c6d2ea') + `<path d="M54 56 L36 80 H49 L43 98 L66 72 H52 L60 56 Z" fill="#ffd23f"/>`,
	suitcase: () =>
		`<path d="M36 28 V16 Q36 10 42 10 H58 Q64 10 64 16 V28" fill="none" stroke="#ffffff" stroke-width="6"/><rect x="10" y="26" width="80" height="60" rx="11" fill="#ff8a4c"/><path d="M28 26 V86 M72 26 V86" stroke="#c95a24" stroke-width="6"/><rect x="41" y="48" width="18" height="13" rx="3" fill="#ffe1b8"/><path d="M24 86 V93 M76 86 V93" stroke="#ffffff" stroke-width="7" stroke-linecap="round"/>`,
	sun: () => sunRays(50, 50, 36, 45, 7, '#ffc02e') + `<circle cx="50" cy="50" r="27" fill="#ffd84d"/>`,
	target: (v) => {
		const on = Math.round(v * 3);
		const c = (i: number) => (on >= i ? '#ff5f57' : '#ffffff');
		const o = (i: number) => (on >= i ? 1 : 0.22);
		return `<circle cx="48" cy="52" r="42" fill="${c(3)}" fill-opacity="${o(3)}"/><circle cx="48" cy="52" r="33" fill="#ffffff"/><circle cx="48" cy="52" r="24" fill="${on >= 2 ? '#ff5f57' : '#c9ccd6'}"/><circle cx="48" cy="52" r="15" fill="#ffffff"/><circle cx="48" cy="52" r="7" fill="${on >= 1 ? '#ff5f57' : '#c9ccd6'}"/><path d="M48 52 L82 18" stroke="#2a3a66" stroke-width="5" stroke-linecap="round"/><path d="M76 24 L78 10 L90 2 L90 12 L98 12 L90 24 Z" fill="#4db8ff"/>`;
	},
	ticket: () =>
		`<g transform="rotate(-14 50 50)"><path d="M6 28 H94 V42 A9 9 0 0 0 94 60 V74 H6 V60 A9 9 0 0 0 6 42 Z" fill="#ffcf4d"/><path d="M66 32 V70" stroke="#a86a10" stroke-width="3" stroke-dasharray="4 5"/><path d="M34 37 L38.5 47 L49 48 L41 55 L43.5 65.5 L34 60 L24.5 65.5 L27 55 L19 48 L29.5 47 Z" fill="#a3260f"/></g>`,
	trophy: () =>
		`<path d="M26 20 H10 Q10 46 32 48 M74 20 H90 Q90 46 68 48" fill="none" stroke="#e8a62c" stroke-width="7" stroke-linecap="round" stroke-linejoin="round"/><path d="M24 10 H76 V34 Q76 62 50 64 Q24 62 24 34 Z" fill="#ffcf4d"/><path d="M34 18 V34 Q34 46 41 52" fill="none" stroke="#fff0bd" stroke-width="6" stroke-linecap="round"/><path d="M45 62 H55 V76 H45 Z" fill="#e8a62c"/><rect x="28" y="75" width="44" height="15" rx="5" fill="#ffcf4d"/>`
};

/** Les illustrations plus larges que hautes (largeur pour 100 de haut). */
const WIDTHS: Record<string, number> = { route: 240 };
/** Le niveau d'une illustration qui n'en reçoit pas. */
const FULL: Record<string, number> = { route: 0.5, plant: 0.75, glass: 0.7, mug: 0.8, coins: 0.7, battery: 0.8 };

// Sur un fond clair, le blanc et le jaune s'effacent : le trait blanc prend
// l'encre du thème, le jaune vire à l'orange. Quelques corps ont leur teinte.
const ORANGE = Object.fromEntries(['#ffd23f', '#ffd84d', '#ffcf4d', '#ffc02e'].map((c) => [c, '#e87200']));
const CLOUDS = { '#ffffff': '#7488b0', '#b9cdec': '#a3b4d4', '#a9bddd': '#a3b4d4', '#c6d2ea': '#66799f', '#7f8fb5': '#95a5c6', '#d9f1ff': '#3f8fd6' };
const ON_BRIGHT: Record<string, Record<string, string>> = {
	cloud: CLOUDS,
	'cloud-sun': CLOUDS,
	rain: CLOUDS,
	snow: CLOUDS,
	storm: CLOUDS,
	book: { '#fff6e2': '#3d6fb8', '#f1dfbd': '#2f5a9c', '#c9ab74': '#dbe7ff' },
	mug: { '#ffffff': '#2aa89a' },
	dumbbell: { '#dfe4ee': '#8b93a7' },
	coins: { '#d9922a': '#a85800', '#f0b233': '#f59a2e' },
	// Le disque plein, la part éclairée claire dessus.
	moon: { '#ffffff" fill-opacity="0.13': '#2b3560' },
	trophy: { '#e8a62c': '#b85a00', '#fff0bd': '#ffd9a0' }
};

export function artWidth(name: string): number {
	return Object.hasOwn(WIDTHS, name) ? WIDTHS[name] : 100;
}

/** Une illustration. `ink` : l'encre du thème quand son fond est clair. */
export function art(name: string, level?: number, ink?: string): string {
	if (!Object.hasOwn(ART, name)) return '';
	const v = typeof level === 'number' && Number.isFinite(level) ? Math.max(0, Math.min(1, level)) : (FULL[name] ?? 1);
	let svg = ART[name](v);
	if (ink) {
		const swap = { '#ffffff': ink, ...ORANGE, ...ON_BRIGHT[name] };
		for (const [from, to] of Object.entries(swap).sort((a, b) => b[0].length - a[0].length)) svg = svg.replaceAll(from, to);
	}
	return svg;
}

// Les décors : posés au bas de la carte, dans un cadre de 760 × 385 (la
// taille L) dont M et S montrent le bas. `a` et `b` : les accents du thème,
// `ink` : son encre, `shade` : la teinte des grandes surfaces (couleur et
// opacité en attributs). Deux surfaces au plus se recouvrent : le texte
// discret garde 4,5:1 par-dessus dans tous les thèmes.
const SCENES: Record<string, (a: string, b: string, ink: string, shade: string) => string> = {
	city: (_a, b, _ink, shade) => {
		const towers = [[0, 60, 54], [58, 100, 46], [108, 74, 60], [172, 132, 44], [220, 92, 66], [290, 62, 40], [334, 116, 56], [394, 84, 48], [446, 146, 40], [490, 100, 62], [556, 70, 46], [606, 124, 54], [664, 88, 44], [712, 110, 48]];
		return towers
			.map(([x, h, w], i) => {
				const lights = Array.from({ length: Math.floor(h / 26) }, (_, r) => `<rect x="${x + 10 + ((i + r) % 2) * (w - 28)}" y="${385 - h + 12 + r * 22}" width="7" height="9" fill="${b}" fill-opacity="0.4"/>`).join('');
				return `<rect x="${x}" y="${385 - h}" width="${w}" height="${h}" ${shade}/>${lights}`;
			})
			.join('');
	},
	confetti: (a, b, ink) =>
		Array.from({ length: 46 }, (_, i) => {
			const x = (i * 167 + 31) % 760;
			const y = (i * 97 + 13) % 385;
			const c = [a, b, ink][i % 3];
			return i % 4 === 0
				? `<circle cx="${x}" cy="${y}" r="4" fill="${c}" fill-opacity="0.3"/>`
				: `<rect x="${x}" y="${y}" width="12" height="5" rx="2" transform="rotate(${(i * 47) % 180} ${x} ${y})" fill="${c}" fill-opacity="0.3"/>`;
		}).join(''),
	dunes: (_a, _b, _ink, shade) =>
		`<path d="M0 330 Q190 240 400 320 T760 290 V385 H0 Z" ${shade}/><path d="M0 365 Q240 290 470 352 T760 330 V385 H0 Z" ${shade}/>`,
	grid: (_a, _b, ink) =>
		`<path d="${Array.from({ length: 20 }, (_, i) => `M${i * 40} 0 V385`).join(' ')} ${Array.from({ length: 10 }, (_, i) => `M0 ${385 - i * 40} H760`).join(' ')}" stroke="${ink}" stroke-opacity="0.06" stroke-width="1.5"/>`,
	hills: (_a, _b, _ink, shade) =>
		`<ellipse cx="700" cy="420" rx="210" ry="130" ${shade}/><ellipse cx="150" cy="430" rx="340" ry="110" ${shade}/><ellipse cx="480" cy="450" rx="300" ry="100" ${shade}/>`,
	mountains: (_a, _b, _ink, shade) =>
		`<path d="M0 385 L120 270 L210 340 L330 235 L470 350 L590 250 L760 360 V385 Z" ${shade}/><path d="M0 385 V350 L90 315 L240 375 L420 300 L560 365 L680 310 L760 345 V385 Z" ${shade}/>`,
	rays: (_a, _b, _ink, shade) =>
		Array.from({ length: 12 }, (_, i) => {
			const p = (k: number) => {
				const t = ((k * 7.5 + 90) * Math.PI) / 180;
				return `${f(760 + Math.cos(t) * 1000)} ${f(Math.sin(t) * 1000)}`;
			};
			return i % 2 ? '' : `<path d="M760 0 L${p(i)} L${p(i + 1)} Z" ${shade}/>`;
		}).join(''),
	rings: (_a, _b, _ink, shade) =>
		[90, 170, 250, 330].map((r) => `<path d="M${720 - r} 350 a${r} ${r} 0 1 0 ${2 * r} 0 a${r} ${r} 0 1 0 ${-2 * r} 0 M${742 - r} 350 a${r - 22} ${r - 22} 0 1 1 ${2 * r - 44} 0 a${r - 22} ${r - 22} 0 1 1 ${44 - 2 * r} 0" fill-rule="evenodd" ${shade}/>`).join(''),
	stars: (_a, b, ink) =>
		Array.from({ length: 54 }, (_, i) => {
			const x = f(noise(i) * 760);
			const y = f(noise(i + 100) * 385);
			return `<circle cx="${x}" cy="${y}" r="${i % 7 === 0 ? 2.6 : 1.4}" fill="${i % 9 === 0 ? b : ink}" fill-opacity="${i % 3 ? 0.4 : 0.7}"/>`;
		}).join(''),
	waves: (_a, _b, _ink, shade) =>
		`<path d="M0 318 Q48 296 95 318 T190 318 T285 318 T380 318 T475 318 T570 318 T665 318 T760 318 V385 H0 Z" ${shade}/><path d="M0 345 Q63 322 127 345 T253 345 T380 345 T507 345 T633 345 T760 345 V385 H0 Z" ${shade}/>`
};

/** Un décor, dans les couleurs d'un thème. */
export function scene(name: string, look: Look): string {
	if (!Object.hasOwn(SCENES, name)) return '';
	const { accent, 'accent-2': second, text } = look.tokens;
	// Un fond de couleur se fonce (le texte clair n'en lit que mieux) ; un
	// fond clair ou presque noir reçoit un voile de l'encre.
	const shade = look.deep ? 'fill="#000000" fill-opacity="0.14"' : `fill="${text}" fill-opacity="0.05"`;
	return SCENES[name](accent, second, text, shade);
}

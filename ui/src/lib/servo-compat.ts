// Contournements pour Servo 0.8, le moteur du shell Hubio.
//
// Servo dessine un SVG en ligne à part (sans la cascade CSS de la page) : la
// valeur `currentColor` de l'attribut stroke y devient du noir. Les icônes
// Lucide sur fond sombre (bouton principal) étaient donc invisibles. Ici, on
// remplace `currentColor` par la couleur calculée du texte, et on le refait
// quand le DOM change. Ailleurs que sous Servo, rien n'est fait.

const SELECTOR = 'svg[stroke="currentColor"], svg[data-hubio-stroke]';

// Le moteur SVG de Servo ne lit que les couleurs simples (pas oklch) : on
// convertit la couleur calculée en rgb() en la peignant sur un canvas 1×1.
const cache = new Map<string, string>();
let ctx: CanvasRenderingContext2D | null = null;
function enRgb(couleur: string): string {
	const connue = cache.get(couleur);
	if (connue) return connue;
	ctx ??= Object.assign(document.createElement('canvas'), { width: 1, height: 1 }).getContext('2d', {
		willReadFrequently: true
	});
	let rgb = couleur;
	if (ctx) {
		ctx.clearRect(0, 0, 1, 1);
		ctx.fillStyle = couleur;
		ctx.fillRect(0, 0, 1, 1);
		const [r, g, b, a] = ctx.getImageData(0, 0, 1, 1).data;
		rgb = a === 255 ? `rgb(${r}, ${g}, ${b})` : `rgba(${r}, ${g}, ${b}, ${(a / 255).toFixed(3)})`;
	}
	cache.set(couleur, rgb);
	return rgb;
}

function peindre(racine: ParentNode) {
	for (const svg of racine.querySelectorAll<SVGElement>(SELECTOR)) {
		const couleur = enRgb(getComputedStyle(svg).color);
		svg.setAttribute('data-hubio-stroke', '');
		if (svg.getAttribute('stroke') !== couleur) svg.setAttribute('stroke', couleur);
	}
}

export function estServo(): boolean {
	return typeof navigator !== 'undefined' && /Servo/i.test(navigator.userAgent);
}

/** Active les contournements sous Servo. Renvoie une fonction d'arrêt. */
export function activerCompatServo(): () => void {
	if (!estServo()) return () => {};
	let prevu = false;
	const planifier = () => {
		if (prevu) return;
		prevu = true;
		requestAnimationFrame(() => {
			prevu = false;
			peindre(document);
		});
	};
	const obs = new MutationObserver(planifier);
	obs.observe(document.body, { subtree: true, childList: true, attributes: true, attributeFilter: ['class', 'disabled'] });
	planifier();
	return () => obs.disconnect();
}

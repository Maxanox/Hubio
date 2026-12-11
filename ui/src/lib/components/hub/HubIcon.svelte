<script lang="ts" module>
	// L'icône d'un hub : comme celle d'une app (carré teinté, icône Lucide de
	// la même teinte), l'icône tirée de quelques mots du nom, la teinte de
	// l'identifiant. Mêmes précautions Servo qu'AppIcon : couleur lue une
	// fois, un numéro par exemplaire, une taille = une classe.
	import { tints } from '#lib/palette.js';
	import LayersIcon from '@lucide/svelte/icons/layers';
	import SendIcon from '@lucide/svelte/icons/send';
	import BriefcaseIcon from '@lucide/svelte/icons/briefcase';
	import HouseIcon from '@lucide/svelte/icons/house';
	import CodeXmlIcon from '@lucide/svelte/icons/code-xml';
	import GraduationCapIcon from '@lucide/svelte/icons/graduation-cap';
	import HeartPulseIcon from '@lucide/svelte/icons/heart-pulse';
	import LandmarkIcon from '@lucide/svelte/icons/landmark';
	import ReceiptIcon from '@lucide/svelte/icons/receipt';
	import CalendarIcon from '@lucide/svelte/icons/calendar';
	import BookOpenIcon from '@lucide/svelte/icons/book-open';
	import UsersIcon from '@lucide/svelte/icons/users';

	const mots: [RegExp, typeof LayersIcon][] = [
		[/voyage|vacances|trip|séjour|sejour|week-end/i, SendIcon],
		[/client|devis|travail|boulot|mission/i, BriefcaseIcon],
		[/maison|appart|logement|déménag|demenag/i, HouseIcon],
		[/projet|code|dev|hubio|appli/i, CodeXmlIcon],
		[/cours|école|ecole|études|etudes|stage|thèse|these/i, GraduationCapIcon],
		[/santé|sante|médec|medec|sport/i, HeartPulseIcon],
		[/impôt|impot|banque|admin|papiers/i, LandmarkIcon],
		[/facture|budget|compta|dépense|depense/i, ReceiptIcon],
		[/agenda|planning|événement|evenement|mariage|fête|fete/i, CalendarIcon],
		[/lecture|livre|écriture|ecriture|roman/i, BookOpenIcon],
		[/famille|amis|association|équipe|equipe/i, UsersIcon]
	];

	let numero = 0;

	function teinte(id: string): readonly [number, number, number] {
		let h = 7;
		for (const c of id) h = (h * 31 + c.charCodeAt(0)) >>> 0;
		return tints[h % tints.length];
	}

	/** L'icône et la couleur d'un hub, pour qui l'affiche sans le carré (une pastille). */
	export function iconeDuHub(id: string, name: string): { icone: typeof LayersIcon; couleur: string } {
		return {
			icone: mots.find(([re]) => re.test(name))?.[1] ?? LayersIcon,
			couleur: `rgb(${teinte(id).join(', ')})`
		};
	}
</script>

<script lang="ts">
	import { untrack } from 'svelte';

	let { id, name, size = 'md' }: { id: string; name: string; size?: 'md' | 'sm' } = $props();
	const Icone = untrack(() => mots.find(([re]) => re.test(name))?.[1] ?? LayersIcon);
	const rgb = untrack(() => teinte(id).join(', '));
	const n = ++numero;
	const taille = { md: 'size-5', sm: 'size-3.5' } as const;
</script>

<span class={['icone', size]} style:background="rgba({rgb}, 0.14)" style:border-color="rgba({rgb}, 0.2)">
	<Icone class={taille[size]} color="rgb({rgb})" strokeWidth={1.75} data-n={n} />
</span>

<style>
	.icone {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		flex: none;
		border: 1px solid transparent;
	}
	.md {
		width: 2.75rem;
		height: 2.75rem;
		border-radius: var(--hb-radius-md);
	}
	.sm {
		width: 1.5rem;
		height: 1.5rem;
		border-radius: 0.4rem;
	}
</style>

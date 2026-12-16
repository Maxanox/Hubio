<script lang="ts" module>
	// L'icône d'une app, d'un agent ou d'un service : un carré arrondi à peine teinté et une
	// icône Lucide de la même teinte, tirée de l'identifiant (stable d'un
	// démarrage à l'autre). Les SVG reçoivent leur couleur à la création (Servo).
	import { tints } from '#lib/palette.js';
	import AppWindowIcon from '@lucide/svelte/icons/app-window';
	import BotIcon from '@lucide/svelte/icons/bot';
	import HandIcon from '@lucide/svelte/icons/hand';
	import FolderInputIcon from '@lucide/svelte/icons/folder-input';
	import NotebookPenIcon from '@lucide/svelte/icons/notebook-pen';
	import ShieldCheckIcon from '@lucide/svelte/icons/shield-check';
	import FileTextIcon from '@lucide/svelte/icons/file-text';
	import WandSparklesIcon from '@lucide/svelte/icons/wand-sparkles';
	import BlocksIcon from '@lucide/svelte/icons/blocks';
	import LayoutDashboardIcon from '@lucide/svelte/icons/layout-dashboard';
	import PuzzleIcon from '@lucide/svelte/icons/puzzle';
	import TypeIcon from '@lucide/svelte/icons/type';
	import SparklesIcon from '@lucide/svelte/icons/sparkles';
	import SheetIcon from '@lucide/svelte/icons/sheet';

	const connues = {
		'org.hubio.hello': HandIcon,
		'org.hubio.docs': FileTextIcon,
		'org.hubio.tables': SheetIcon,
		'org.hubio.file-sorter': FolderInputIcon,
		'org.hubio.folder-summarizer': NotebookPenIcon,
		'org.hubio.app-builder': BlocksIcon,
		'org.hubio.general-agent': SparklesIcon,
		'org.hubio.text-tools': TypeIcon,
		'hubio:agents': ShieldCheckIcon,
		'hubio:confier': WandSparklesIcon
	} as Record<string, typeof AppWindowIcon>;

	let numero = 0;

	function teinte(id: string): readonly [number, number, number] {
		let h = 0;
		for (const c of id) h = (h * 31 + c.charCodeAt(0)) >>> 0;
		return tints[h % tints.length];
	}
</script>

<script lang="ts">
	import { untrack } from 'svelte';

	let { id, kind, size = 'lg' }: { id: string; kind: string; size?: 'xl' | 'lg' | 'sm' | 'xs' } = $props();
	// Une app générée par le créateur d'apps (`user.…`) : une icône de tableau.
	const Icone = $derived(
		connues[id] ??
			(kind === 'agent'
				? BotIcon
				: kind === 'service'
					? PuzzleIcon
					: id.startsWith('user.')
						? LayoutDashboardIcon
						: AppWindowIcon)
	);
	// La teinte est lue une fois : une couleur réactive fait disparaître, sous
	// Servo, les autres exemplaires de la même icône. Un identifiant ne change
	// pas pendant la vie de l'icône (listes à clé).
	const rgb = untrack(() => teinte(id).join(', '));
	// Chaque exemplaire porte un numéro : sous Servo, de deux SVG au contenu
	// identique, un seul s'affiche.
	const n = ++numero;
	// Une taille = une classe : sous Servo, retailler le SVG par une règle CSS
	// du parent fait disparaître les autres exemplaires de la même icône.
	const taille = { xl: 'size-8', lg: 'size-6', sm: 'size-4', xs: 'size-3' } as const;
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
	.xl {
		width: 4.5rem;
		height: 4.5rem;
		border-radius: 1.25rem;
	}
	.lg {
		width: 3rem;
		height: 3rem;
		border-radius: var(--hb-radius-md);
	}
	.sm {
		width: 1.75rem;
		height: 1.75rem;
		border-radius: var(--hb-radius-sm);
	}
	.xs {
		width: 1.25rem;
		height: 1.25rem;
		border-radius: 0.375rem;
	}
</style>

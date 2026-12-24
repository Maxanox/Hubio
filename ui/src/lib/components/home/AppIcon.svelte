<script lang="ts" module>
	// L'icône d'une app, d'un agent ou d'un service : un carré arrondi à peine teinté et une
	// icône Phosphor en deux tons de la même teinte (docs/icons.md), tirée de l'identifiant (stable d'un
	// démarrage à l'autre). Les SVG reçoivent leur couleur à la création (Servo).
	import { memo } from '#lib/memo.js';
	import { appTint } from '#lib/palette.svelte.js';
	import type { IconComponent } from '#lib/icon.js';
	import AppWindowIcon from 'phosphor-svelte/lib/AppWindowIcon';
	import RobotIcon from 'phosphor-svelte/lib/RobotIcon';
	import PuzzlePieceIcon from 'phosphor-svelte/lib/PuzzlePieceIcon';
	import SquaresFourIcon from 'phosphor-svelte/lib/SquaresFourIcon';
	import HandWavingIcon from 'phosphor-svelte/lib/HandWavingIcon';
	import FileTextIcon from 'phosphor-svelte/lib/FileTextIcon';
	import TableIcon from 'phosphor-svelte/lib/TableIcon';
	import FolderOpenIcon from 'phosphor-svelte/lib/FolderOpenIcon';
	import NotebookIcon from 'phosphor-svelte/lib/NotebookIcon';
	import ToolboxIcon from 'phosphor-svelte/lib/ToolboxIcon';
	import PaintBrushIcon from 'phosphor-svelte/lib/PaintBrushIcon';
	import HouseLineIcon from 'phosphor-svelte/lib/HouseLineIcon';
	import BrowserIcon from 'phosphor-svelte/lib/BrowserIcon';
	import SparkleIcon from 'phosphor-svelte/lib/SparkleIcon';
	import TextAaIcon from 'phosphor-svelte/lib/TextAaIcon';
	import ShieldCheckIcon from 'phosphor-svelte/lib/ShieldCheckIcon';
	import MagicWandIcon from 'phosphor-svelte/lib/MagicWandIcon';

	const known: Record<string, IconComponent> = {
		'org.hubio.hello': HandWavingIcon,
		'org.hubio.docs': FileTextIcon,
		'org.hubio.tables': TableIcon,
		'org.hubio.file-sorter': FolderOpenIcon,
		'org.hubio.folder-summarizer': NotebookIcon,
		'org.hubio.app-builder': ToolboxIcon,
		'org.hubio.widget-builder': PaintBrushIcon,
		'org.hubio.home': HouseLineIcon,
		'org.hubio.web-pages': BrowserIcon,
		'org.hubio.assistant': SparkleIcon,
		'org.hubio.general-agent': SparkleIcon,
		'org.hubio.text-tools': TextAaIcon,
		'hubio:agents': ShieldCheckIcon,
		'hubio:confier': MagicWandIcon
	};

	let number = 0;
</script>

<script lang="ts">
	let { id, kind, size = 'lg' }: { id: string; kind: string; size?: 'xl' | 'lg' | 'sm' | 'xs' } = $props();
	// Une app générée par le créateur d'apps (`user.…`) : une icône de tableau.
	const Icon = $derived(
		known[id] ??
			(kind === 'agent'
				? RobotIcon
				: kind === 'service'
					? PuzzlePieceIcon
					: id.startsWith('user.')
						? SquaresFourIcon
						: AppWindowIcon)
	);
	/** The icon the app comes with (in an <img>: its SVG never runs). */
	const own = $derived(kind === 'app' ? memo.apps.find((a) => a.id === id)?.icon : undefined);
	// It only changes with the theme (Settings › Appearance).
	const rgb = $derived(appTint(id).join(', '));
	// Chaque exemplaire porte un numéro : sous Servo, de deux SVG au contenu
	// identique, un seul s'affiche.
	const n = ++number;
	// Une taille = une classe : sous Servo, retailler le SVG par une règle CSS
	// du parent fait disparaître les autres exemplaires de la même icône.
	const sizeClass = { xl: 'size-8', lg: 'size-6', sm: 'size-4', xs: 'size-3' } as const;
</script>

{#if own}
	<img class={['icon', size]} src={own} alt="" />
{:else}
<span class={['icon', size]} style:background="rgba({rgb}, 0.14)" style:border-color="rgba({rgb}, 0.2)">
	<Icon class={sizeClass[size]} color="rgb({rgb})" weight="duotone" data-n={n} />
</span>
{/if}

<style>
	.icon {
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

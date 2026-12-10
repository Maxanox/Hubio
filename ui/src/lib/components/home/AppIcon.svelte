<script lang="ts" module>
	// L'icône d'une entrée du lanceur : un carré arrondi en dégradé, dont la
	// couleur vient de l'identifiant (stable d'un démarrage à l'autre), avec une
	// icône Lucide blanche. Les SVG reçoivent leur couleur à la création (Servo).
	import AppWindowIcon from '@lucide/svelte/icons/app-window';
	import BotIcon from '@lucide/svelte/icons/bot';
	import HandIcon from '@lucide/svelte/icons/hand';
	import FolderInputIcon from '@lucide/svelte/icons/folder-input';
	import NotebookPenIcon from '@lucide/svelte/icons/notebook-pen';
	import ShieldCheckIcon from '@lucide/svelte/icons/shield-check';
	import StickyNoteIcon from '@lucide/svelte/icons/sticky-note';
	import WandSparklesIcon from '@lucide/svelte/icons/wand-sparkles';

	const degrades = [
		['rgb(99 102 241)', 'rgb(168 85 247)'],
		['rgb(14 165 233)', 'rgb(34 211 238)'],
		['rgb(16 185 129)', 'rgb(132 204 22)'],
		['rgb(245 158 11)', 'rgb(239 68 68)'],
		['rgb(236 72 153)', 'rgb(244 114 182)'],
		['rgb(59 130 246)', 'rgb(99 102 241)'],
		['rgb(249 115 22)', 'rgb(234 179 8)'],
		['rgb(20 184 166)', 'rgb(59 130 246)']
	];

	const connues = {
		'org.hubio.hello': HandIcon,
		'org.hubio.notes': StickyNoteIcon,
		'org.hubio.file-sorter': FolderInputIcon,
		'org.hubio.note-taker': NotebookPenIcon,
		'hubio:agents': ShieldCheckIcon,
		'hubio:confier': WandSparklesIcon
	} as Record<string, typeof AppWindowIcon>;

	function degrade(id: string): string {
		let h = 0;
		for (const c of id) h = (h * 31 + c.charCodeAt(0)) >>> 0;
		const [a, b] = degrades[h % degrades.length];
		return `linear-gradient(135deg, ${a}, ${b})`;
	}
</script>

<script lang="ts">
	let { id, kind, size = 'lg' }: { id: string; kind: string; size?: 'lg' | 'sm' } = $props();
	const Icone = $derived(connues[id] ?? (kind === 'agent' ? BotIcon : AppWindowIcon));
</script>

<span class={['icone', size]} style:background={degrade(id)}>
	<Icone class={size === 'lg' ? 'size-7' : 'size-4'} color="rgb(255, 255, 255)" strokeWidth={1.75} />
</span>

<style>
	.icone {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		flex: none;
		box-shadow:
			inset 0 1px 0 rgb(255 255 255 / 0.25),
			0 8px 20px rgb(0 0 0 / 0.3);
	}
	.lg {
		width: 3.5rem;
		height: 3.5rem;
		border-radius: 1rem;
	}
	.sm {
		width: 1.75rem;
		height: 1.75rem;
		border-radius: 0.5rem;
	}
</style>

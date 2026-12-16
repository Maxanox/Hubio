<script lang="ts" module>
	// L'icône d'une entrée de Pulse : un rond teinté et une icône Lucide
	// (couleur donnée à la création, Servo), ou l'icône de l'app qui parle.
	import SparklesIcon from '@lucide/svelte/icons/sparkles';
	import SendIcon from '@lucide/svelte/icons/send';
	import CheckIcon from '@lucide/svelte/icons/check';
	import TriangleAlertIcon from '@lucide/svelte/icons/triangle-alert';
	import HandIcon from '@lucide/svelte/icons/hand';
	import DownloadIcon from '@lucide/svelte/icons/download';
	import BatteryLowIcon from '@lucide/svelte/icons/battery-low';
	import SearchIcon from '@lucide/svelte/icons/search';
	import MoonIcon from '@lucide/svelte/icons/moon';
	import BotIcon from '@lucide/svelte/icons/bot';
	import { ink } from '#lib/palette.js';

	const icones = {
		hubio: SparklesIcon,
		thread: SendIcon,
		check: CheckIcon,
		alert: TriangleAlertIcon,
		ask: HandIcon,
		download: DownloadIcon,
		battery: BatteryLowIcon,
		search: SearchIcon,
		moon: MoonIcon,
		working: BotIcon
	} as Record<string, typeof SparklesIcon>;

	/** La couleur d'une teinte (rgb, pour le SVG) et son fond (jeton du thème). */
	export const teintes: Record<string, [string, string]> = {
		accent: [ink.accent, 'var(--hb-accent-soft)'],
		ok: [ink.ok, 'var(--hb-ok-soft)'],
		warn: [ink.warn, 'var(--hb-warn-soft)'],
		danger: [ink.danger, 'var(--hb-danger-soft)'],
		teal: [ink.accent, 'var(--hb-accent-soft)'],
		'': [ink.muted, 'var(--hb-surface-strong)']
	};
	let numero = 0;
</script>

<script lang="ts">
	import { untrack } from 'svelte';
	import AppIcon from '../home/AppIcon.svelte';

	let { icon, tone = '', app }: { icon: string; tone?: string; app?: string } = $props();
	// Lus une fois : une couleur réactive ferait clignoter les SVG sous Servo.
	const [couleur, fond] = untrack(() => teintes[tone] ?? teintes['']);
	const Icone = untrack(() => icones[icon] ?? SparklesIcon);
	const n = numero++;
</script>

{#if app}
	<span class="av app"><AppIcon id={app} kind="app" size="xs" /></span>
{:else}
	<span class="av" style:background={fond}>
		<Icone class="size-3" color={couleur} data-n={n} />
	</span>
{/if}

<style>
	.av {
		display: inline-grid;
		place-items: center;
		flex: none;
		width: 1.125rem;
		height: 1.125rem;
		border-radius: 999px;
	}
	.av.app {
		width: auto;
		height: auto;
		border-radius: 0;
	}
</style>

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
	import { ink } from '#lib/palette.svelte.js';

	const icons = {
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
	export const hue = (tone: string): [string, string] => {
		switch (tone) {
			case 'accent':
			case 'teal':
				return [ink.accent, 'var(--hb-accent-soft)'];
			case 'ok':
				return [ink.ok, 'var(--hb-ok-soft)'];
			case 'warn':
				return [ink.warn, 'var(--hb-warn-soft)'];
			case 'danger':
				return [ink.danger, 'var(--hb-danger-soft)'];
			default:
				return [ink.muted, 'var(--hb-surface-strong)'];
		}
	};
	let number = 0;
	const next = () => number++;
</script>

<script lang="ts">
	import AppIcon from '../home/AppIcon.svelte';

	let { icon, tone = '', app }: { icon: string; tone?: string; app?: string } = $props();
	// Une ligne mise à jour sur place peut changer d'icône (étape → fini) :
	// le SVG est alors recréé avec sa couleur ({#key}), jamais recoloré
	// (une couleur réactive ferait clignoter les SVG sous Servo).
	const colors = $derived(hue(tone));
	const Icon = $derived(icons[icon] ?? SparklesIcon);
	const key = $derived(`${icon}|${tone}|${app ?? ''}`);
</script>

{#key key}
	{#if app}
		<span class="av app"><AppIcon id={app} kind="app" size="xs" /></span>
	{:else}
		<span class="av" style:background={colors[1]}>
			<Icon class="size-3" color={colors[0]} data-n={next()} />
		</span>
	{/if}
{/key}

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

<script lang="ts" module>
	// L'icône d'une entrée de Pulse : un rond teinté et une icône Lucide
	// (couleur donnée à la création, Servo), ou l'icône de l'app qui parle.
	import NotebookPenIcon from '@lucide/svelte/icons/notebook-pen';
	import SparklesIcon from '@lucide/svelte/icons/sparkles';
	import SendIcon from '@lucide/svelte/icons/send';
	import CheckIcon from '@lucide/svelte/icons/check';
	import TriangleAlertIcon from '@lucide/svelte/icons/triangle-alert';
	import HandIcon from '@lucide/svelte/icons/hand';
	import DownloadIcon from '@lucide/svelte/icons/download';
	import BatteryLowIcon from '@lucide/svelte/icons/battery-low';
	import SearchIcon from '@lucide/svelte/icons/search';
	import Volume2Icon from '@lucide/svelte/icons/volume-2';
	import VolumeXIcon from '@lucide/svelte/icons/volume-x';
	import SunIcon from '@lucide/svelte/icons/sun';
	import MoonIcon from '@lucide/svelte/icons/moon';
	import BotIcon from '@lucide/svelte/icons/bot';
	import CalendarIcon from '@lucide/svelte/icons/calendar';
	import BellIcon from '@lucide/svelte/icons/bell';
	import TimerIcon from '@lucide/svelte/icons/timer';
	import CameraIcon from '@lucide/svelte/icons/camera';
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
		sound: Volume2Icon,
		muted: VolumeXIcon,
		brightness: SunIcon,
		working: BotIcon,
		calendar: CalendarIcon,
		bell: BellIcon,
		timer: TimerIcon,
		image: CameraIcon,
		doc: NotebookPenIcon
	} as Record<string, typeof SparklesIcon>;

	/** La couleur d'une teinte (rgb, pour le SVG) et son fond (jeton du thème).
	 *  Read each time: the theme may have changed. */
	const hueOf = (tone: string): [string, string] =>
		tone === 'accent' || tone === 'teal'
			? [ink.accent, 'var(--hb-accent-soft)']
			: tone === 'ok'
				? [ink.ok, 'var(--hb-ok-soft)']
				: tone === 'warn'
					? [ink.warn, 'var(--hb-warn-soft)']
					: tone === 'danger'
						? [ink.danger, 'var(--hb-danger-soft)']
						: [ink.muted, 'var(--hb-surface-strong)'];
	let number = 0;
	const next = () => number++;
</script>

<script lang="ts">
	import AppIcon from '../home/AppIcon.svelte';

	let { icon, tone = '', app }: { icon: string; tone?: string; app?: string } = $props();
	// Une ligne mise à jour sur place peut changer d'icône (étape → fini) :
	// le SVG est alors recréé avec sa couleur ({#key}), jamais recoloré
	// (une couleur réactive ferait clignoter les SVG sous Servo).
	const hue = $derived(hueOf(tone));
	const Icon = $derived(icons[icon] ?? SparklesIcon);
	const key = $derived(`${icon}|${hue[0]}|${app ?? ''}`);
</script>

{#key key}
	{#if app}
		<span class="av app"><AppIcon id={app} kind="app" size="xs" /></span>
	{:else}
		<span class="av" style:background={hue[1]}>
			<Icon class="size-3" color={hue[0]} data-n={next()} />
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

<script lang="ts" module>
	let numero = 0;
</script>

<script lang="ts">
	// La marque de Hubio, l'agent natif : le seul dégradé de l'interface.
	import SparklesIcon from '@lucide/svelte/icons/sparkles';

	// Un numéro par exemplaire, comme dans AppIcon (deux SVG identiques sous Servo).
	const n = ++numero;

	let { size = 'md' }: { size?: 'lg' | 'md' | 'sm' } = $props();
	const icone = { lg: 'size-5', md: 'size-3.5', sm: 'size-2.5' } as const;
</script>

<span class={['marque', size]} aria-hidden="true">
	<SparklesIcon class={icone[size]} color="rgb(255, 255, 255)" strokeWidth={1.75} data-n={n} />
</span>

<style>
	.marque {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		flex: none;
		background: linear-gradient(140deg, rgb(126 134 255), rgb(170 120 240));
	}
	.lg {
		width: 2.5rem;
		height: 2.5rem;
		border-radius: var(--hb-radius-md);
	}
	.md {
		width: 1.5rem;
		height: 1.5rem;
		border-radius: 0.45rem;
	}
	.sm {
		width: 1rem;
		height: 1rem;
		border-radius: 0.3rem;
	}
</style>

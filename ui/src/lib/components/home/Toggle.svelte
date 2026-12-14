<script lang="ts">
	// Un interrupteur (oui / non). Un bouton, pas une case à cocher : sous
	// Servo, une case non cochée ne s'affiche pas.
	let {
		on,
		label,
		disabled = false,
		onchange
	}: { on: boolean; label: string; disabled?: boolean; onchange: (on: boolean) => void } = $props();
</script>

<button
	type="button"
	class={['bascule', on && 'on']}
	role="switch"
	aria-checked={on}
	aria-label={label}
	{disabled}
	onclick={() => onchange(!on)}
><span></span></button>

<style>
	.bascule {
		position: relative;
		flex: none;
		width: 2.25rem;
		height: 1.375rem;
		box-sizing: border-box;
		border: 1px solid var(--hb-line-strong);
		border-radius: 0.7rem;
		background: var(--hb-surface-strong);
	}
	.bascule span {
		position: absolute;
		top: 0.125rem;
		left: 0.125rem;
		width: 1rem;
		height: 1rem;
		border-radius: 50%;
		background: var(--hb-text-3);
	}
	.bascule.on {
		border-color: transparent;
		background: var(--hb-accent);
	}
	.bascule.on span {
		left: 1rem;
		background: var(--hb-bg);
	}
	.bascule:disabled {
		opacity: 0.4;
	}
</style>

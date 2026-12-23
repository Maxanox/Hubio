<script lang="ts">
	// A value to drag. Drawn by us: Servo has no `<input type="range">` that
	// follows the theme. Mouse, wheel and arrow keys.
	let {
		value,
		label,
		min = 0,
		onchange
	}: { value: number; label: string; min?: number; onchange: (value: number) => void } = $props();

	let track: HTMLElement | undefined = $state();
	let held = $state(false);

	const clamp = (v: number) => Math.round(Math.min(100, Math.max(min, v)));
	function to(e: MouseEvent) {
		const r = track!.getBoundingClientRect();
		const v = clamp(((e.clientX - r.x) / r.width) * 100);
		if (v !== value) onchange(v);
	}
	function press(e: MouseEvent) {
		if (e.button !== 0) return;
		held = true;
		to(e);
	}
	function key(e: KeyboardEvent) {
		const by = { ArrowRight: 5, ArrowUp: 5, ArrowLeft: -5, ArrowDown: -5 }[e.key];
		if (!by) return;
		e.preventDefault();
		onchange(clamp(value + by));
	}
	function wheel(e: WheelEvent) {
		e.preventDefault();
		onchange(clamp(value - Math.sign(e.deltaY) * 2));
	}
</script>

<svelte:window onmousemove={(e) => held && to(e)} onmouseup={() => (held = false)} />

<div
	bind:this={track}
	class={['slider', held && 'held']}
	role="slider"
	tabindex="0"
	aria-label={label}
	aria-valuemin={min}
	aria-valuemax="100"
	aria-valuenow={value}
	onmousedown={press}
	onkeydown={key}
	onwheel={wheel}
>
	<span class="rail"><span class="fill" style:width="{Math.min(100, value)}%"></span></span>
	<span class="knob" style:left="{Math.min(100, value)}%"></span>
</div>

<style>
	.slider {
		position: relative;
		flex: 1;
		height: 1.5rem;
		cursor: pointer;
		outline: none;
	}
	.rail {
		position: absolute;
		left: 0;
		right: 0;
		top: 0.5625rem;
		height: 0.375rem;
		overflow: hidden;
		border-radius: 0.1875rem;
		background: var(--hb-surface-strong);
	}
	.fill {
		display: block;
		height: 100%;
		background: var(--hb-accent);
	}
	.knob {
		position: absolute;
		top: 0.3125rem;
		width: 0.875rem;
		height: 0.875rem;
		margin-left: -0.4375rem;
		border-radius: 50%;
		background: rgb(255, 255, 255);
		box-shadow: 0 1px 4px var(--hb-shadow);
	}
	.slider:focus .knob,
	.held .knob {
		box-shadow:
			0 1px 4px var(--hb-shadow),
			0 0 0 3px var(--hb-accent-soft);
	}
</style>

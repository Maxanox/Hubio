<script lang="ts">
	// One strip of a colour (its hue, its strength): click, drag or arrows.
	// `<input type="color">` needs a dialog the shell does not have.
	let {
		label,
		value,
		max,
		step,
		colors,
		onpick,
		ondone,
		oncancel,
		text
	}: {
		label: string;
		value: number;
		max: number;
		step: number;
		/** The gradient, from 0 to `max`. */
		colors: string[];
		/** While it moves. */
		onpick: (value: number) => void;
		/** Once it is let go. */
		ondone: (value: number) => void;
		/** Let go in a way that does not count. */
		oncancel: () => void;
		/** The value, said aloud. */
		text: string;
	} = $props();

	let bar: HTMLDivElement;
	let dragging = false;
	const at = (e: PointerEvent) => {
		const r = bar.getBoundingClientRect();
		return Math.min(1, Math.max(0, (e.clientX - r.left) / r.width)) * max;
	};
	function down(e: PointerEvent) {
		if (e.button !== 0) return;
		e.preventDefault();
		bar.focus();
		dragging = true;
		onpick(at(e));
	}
	function move(e: PointerEvent) {
		if (dragging) onpick(at(e));
	}
	function up(e: PointerEvent) {
		if (!dragging) return;
		dragging = false;
		ondone(at(e));
	}
	function cancel() {
		if (!dragging) return;
		dragging = false;
		oncancel();
	}
	function key(e: KeyboardEvent) {
		const by = { ArrowLeft: -step, ArrowDown: -step, ArrowRight: step, ArrowUp: step, Home: -max, End: max }[e.key];
		if (!by) return;
		e.preventDefault();
		ondone(Math.min(max, Math.max(0, value + by)));
	}
</script>

<svelte:window onpointermove={move} onpointerup={up} onpointercancel={cancel} />
<div
	bind:this={bar}
	class="strip"
	role="slider"
	tabindex="0"
	aria-label={label}
	aria-valuemin={0}
	aria-valuemax={Math.round(max * 100) / 100}
	aria-valuetext={text}
	aria-valuenow={Math.round(value * 100) / 100}
	style:background="linear-gradient(90deg, {colors.join(', ')})"
	onpointerdown={down}
	onkeydown={key}
>
	<span style:left="{(value / max) * 100}%"></span>
</div>

<style>
	.strip {
		position: relative;
		height: 1.25rem;
		border-radius: 0.625rem;
		cursor: pointer;
		touch-action: none;
	}
	.strip:focus-visible {
		outline: none;
		box-shadow: var(--hb-focus-ring);
	}
	span {
		position: absolute;
		top: 50%;
		width: 1.5rem;
		height: 1.5rem;
		margin: -0.75rem 0 0 -0.75rem;
		border: 3px solid rgb(255, 255, 255);
		border-radius: 50%;
		box-shadow: 0 1px 4px rgb(0 0 0 / 0.45);
		pointer-events: none;
	}
</style>

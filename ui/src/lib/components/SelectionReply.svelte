<script lang="ts">
	// Select a passage of a conversation and a small field opens next to it:
	// what is written there answers that passage. It waits with the others
	// above the conversation's field (ReplyChips.svelte) until the message
	// is sent. Placed inside the scrolling feed (position: relative), so that it
	// follows the text.
	//
	// The field is placed from the mouse, not from the range's rectangles:
	// Servo gives those of whole elements, and of others further down.
	import { onMount, tick } from 'svelte';
	import ArrowUpIcon from '@lucide/svelte/icons/arrow-up';
	import { ink } from '#lib/palette.svelte.js';
	import { isServo } from '#lib/servo-compat.js';
	import { passageOf, type Passage } from '#lib/quotes.js';
	import { n } from './hub/Block.svelte';

	let {
		feed,
		onreply
	}: {
		/** The scrolling element that holds the messages. */
		feed: HTMLElement | undefined;
		onreply: (passage: Passage, reply: string) => void;
	} = $props();

	let passage: Passage | null = $state(null);
	/** What is selected, to show it again once the field has the focus. */
	let range: Range | null = null;
	/** Where the mouse was pressed, then released. */
	let points: { x: number; y: number }[] = [];
	let place = $state({ left: 0, top: 0 });
	let text = $state('');
	let writing = $state(false);
	let box: HTMLElement | undefined = $state();
	let field: HTMLInputElement | undefined = $state();

	const WIDTH = 320;
	const HEIGHT = 44;
	const GAP = 6;
	/** From the mouse to the edge of its line of text. */
	const LINE = 16;

	export function close() {
		passage = null;
		range = null;
		text = '';
		writing = false;
	}

	/** Keeps the reply being written, if there is one (Enter, or the message is sent). */
	export function commit() {
		if (passage && text.trim()) onreply(passage, text.trim());
		if (passage) window.getSelection()?.removeAllRanges();
		close();
	}

	/** Opens the field next to what is selected in the feed, if anything is. */
	function look() {
		if (!feed) return;
		const sel = window.getSelection();
		if (!sel || sel.isCollapsed || sel.rangeCount === 0) {
			if (passage && !writing && !text) close();
			return;
		}
		if (!feed.contains(sel.anchorNode) || !feed.contains(sel.focusNode)) return;
		// Text selected in this very field.
		if (box?.contains(sel.anchorNode)) return;
		const found = passageOf(sel.getRangeAt(0), feed);
		if (!found) return;
		const frame = feed.getBoundingClientRect();
		const x = feed.scrollLeft - frame.left - feed.clientLeft;
		const y = feed.scrollTop - frame.top - feed.clientTop;
		// Selected with the keyboard: next to the block where it ends.
		if (points.length === 0) {
			const node = sel.focusNode instanceof Element ? sel.focusNode : sel.focusNode?.parentElement;
			const block = node?.getBoundingClientRect() ?? frame;
			points = [{ x: block.left, y: block.top + LINE }];
		}
		const top = Math.min(...points.map((p) => p.y)) - LINE;
		const bottom = Math.max(...points.map((p) => p.y)) + LINE;
		const left = Math.min(...points.map((p) => p.x));
		// Above the passage; below it when its top is out of sight.
		const above = top - HEIGHT - GAP;
		const spot = above > frame.top + GAP ? above : Math.min(bottom + GAP, frame.bottom - HEIGHT - GAP);
		place = {
			left: Math.max(8, Math.min(left + x, feed.clientWidth - WIDTH - 8)),
			top: spot + y
		};
		passage = found;
		range = sel.getRangeAt(0).cloneRange();
	}

	/** Servo drops the page's selection when a field takes the focus, but can
	 *  show both: the passage stays highlighted while its reply is written.
	 *  (Elsewhere the field would lose its caret.) */
	async function keepShown() {
		if (!isServo()) return;
		await tick();
		const sel = window.getSelection();
		if (!sel || !range || !sel.isCollapsed) return;
		sel.removeAllRanges();
		sel.addRange(range.cloneRange());
	}

	const inBox = (e: Event) => !!box && e.target instanceof Node && box.contains(e.target);

	onMount(() => {
		/** The mouse was pressed in the feed: its release may end a selection. */
		let selecting = false;
		let timer: ReturnType<typeof setTimeout> | undefined;
		// Only once the drag is over: the field does not chase the mouse.
		const released = (e: Event) => {
			if (inBox(e)) return;
			if (e instanceof KeyboardEvent) {
				if (!e.shiftKey && e.key !== 'Shift') return;
				if (e.target instanceof Element && e.target.matches('input, textarea')) return;
			} else if (!selecting) return;
			if (e instanceof MouseEvent) points = [...points.slice(0, 1), { x: e.clientX, y: e.clientY }];
			clearTimeout(timer);
			timer = setTimeout(look, 0);
		};
		const pressed = (e: Event) => {
			selecting = !inBox(e) && !!feed && e.target instanceof Node && feed.contains(e.target);
			if (selecting && e instanceof MouseEvent) points = [{ x: e.clientX, y: e.clientY }];
			// A press elsewhere drops an empty field, not a reply being written.
			if (passage && !inBox(e) && !text.trim()) close();
		};
		const key = (e: KeyboardEvent) => {
			if (!passage) {
				if (e.shiftKey) points = [];
				return;
			}
			if (e.key === 'Escape') {
				// Closes this field, not the conversation around it.
				e.preventDefault();
				e.stopPropagation();
				window.getSelection()?.removeAllRanges();
				close();
				return;
			}
			// Typing right after selecting writes the reply, no click needed.
			const target = e.target as HTMLElement | null;
			const elsewhere = target && /^(INPUT|TEXTAREA|SELECT|BUTTON)$/.test(target.tagName);
			if (elsewhere || e.ctrlKey || e.metaKey || e.altKey || e.isComposing || e.key.length !== 1 || e.key === ' ') return;
			e.preventDefault();
			text += e.key;
			field?.focus();
			tick().then(() => {
				field?.setSelectionRange(text.length, text.length);
				keepShown();
			});
		};
		document.addEventListener('mouseup', released);
		document.addEventListener('mousedown', pressed, true);
		// Shift + arrows also select.
		document.addEventListener('keyup', released);
		window.addEventListener('keydown', key, true);
		return () => {
			clearTimeout(timer);
			document.removeEventListener('mouseup', released);
			document.removeEventListener('mousedown', pressed, true);
			document.removeEventListener('keyup', released);
			window.removeEventListener('keydown', key, true);
		};
	});

	function onkeydown(e: KeyboardEvent) {
		if (e.key !== 'Enter' || e.isComposing) return;
		e.preventDefault();
		if (text.trim()) commit();
	}
</script>

{#if passage}
	<div class={['reply-box', writing && 'focus']} bind:this={box} style:left="{place.left}px" style:top="{place.top}px" style:width="{WIDTH}px" style:height="{HEIGHT}px">
		<!-- The hint is drawn here: Servo selects a real placeholder on focus(). -->
		{#if !text}<span class="hint">Write a reply</span>{/if}
		<input
			bind:this={field}
			bind:value={text}
			aria-label="Reply to the selected passage"
			autocomplete="off"
			{onkeydown}
			oninput={keepShown}
			onfocus={() => ((writing = true), keepShown())}
			onblur={() => (writing = false)}
		/>
		<button type="button" class="add" disabled={!text.trim()} aria-label="Add the reply" title="Add the reply (Enter)" onclick={commit}>
			<ArrowUpIcon class="size-3.5" color={ink.onLight} strokeWidth={2.25} data-n={n()} />
		</button>
	</div>
{/if}

<style>
	.reply-box {
		position: absolute;
		z-index: 2;
		box-sizing: border-box;
		display: flex;
		align-items: center;
		gap: 0.5rem;
		padding: 0 0.4375rem 0 0.875rem;
		border-radius: var(--hb-radius-lg);
		border: 1px solid var(--hb-line-strong);
		background: var(--hb-menu);
		box-shadow: 0 0.375rem 1.25rem rgb(0 0 0 / 0.45);
	}
	.reply-box.focus {
		border-color: var(--hb-accent);
	}
	.hint {
		position: absolute;
		left: 0.875rem;
		color: var(--hb-text-3);
		font-size: var(--hb-text-sm);
		pointer-events: none;
	}
	input {
		flex: 1;
		min-width: 0;
		height: 100%;
		margin: 0;
		padding: 0;
		border: 0;
		outline: none;
		background: transparent;
		color: var(--hb-text);
		font-family: inherit;
		font-size: var(--hb-text-sm);
	}
	.add {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		flex: none;
		width: 1.75rem;
		height: 1.75rem;
		border: 0;
		border-radius: 0.5rem;
		background: var(--hb-text);
		cursor: pointer;
	}
	.add:disabled {
		opacity: 0.4;
		cursor: default;
	}
</style>

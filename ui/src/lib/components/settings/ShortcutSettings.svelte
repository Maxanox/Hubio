<script lang="ts">
	// Settings › Shortcuts : chaque action de l'OS et ses raccourcis. On en
	// ajoute un en appuyant sur les touches (le shell laisse alors passer ses
	// propres raccourcis jusqu'ici), on en retire un, on revient aux défauts.
	// Le cœur vérifie et garde le tout (crates/hubio-protocol/src/shortcuts.rs) ;
	// l'éditeur prévient avant : combinaison refusée, déjà prise par une autre
	// action, ou déjà utilisée par les apps et le Web.
	import { onDestroy } from 'svelte';
	import { core, shell, type Settings } from '#lib';
	import {
		display,
		comboOf,
		saving,
		type ShortcutAction,
		type ShortcutRow
	} from '#lib/shortcuts.svelte.js';
	import { ink } from '#lib/palette.svelte.js';
	import XIcon from '@lucide/svelte/icons/x';

	let { settings, onchange }: { settings: Settings; onchange: (s: Settings) => void } = $props();

	const rows: ShortcutRow[] = $derived(settings.shortcuts?.actions ?? []);
	const groups = $derived([
		{ title: 'Everywhere', rows: rows.filter((l) => !l.on_a_page) },
		{ title: 'On a Web page', rows: rows.filter((l) => l.on_a_page) }
	]);
	const notes = $derived(settings.shortcuts?.notes ?? {});
	const changed = $derived(rows.some((l) => l.changed));

	/** L'action qui attend une touche, et ce que l'éditeur en dit. */
	let awaiting: ShortcutAction | null = $state(null);
	let error = $state<{ action: ShortcutAction; text: string } | null>(null);
	let said = $state<{ action: ShortcutAction; text: string } | null>(null);

	/** Ce que les apps font déjà de cette combinaison, s'il y a lieu. */
	function warningFor(combo: string): string | undefined {
		return notes[combo]?.warning;
	}

	/** Les choix à envoyer : chaque action changée et ses combinaisons. */
	function choice(action: ShortcutAction, combos: string[] | null): Record<string, string[]> {
		const out: Record<string, string[]> = {};
		for (const l of rows) {
			if (l.id === action) {
				if (combos) out[l.id] = combos;
			} else if (l.changed) {
				out[l.id] = l.combos;
			}
		}
		return out;
	}

	async function save(action: ShortcutAction, combos: string[] | null, message: string) {
		error = null;
		said = null;
		try {
			onchange(await core.setSettings({ shortcuts: choice(action, combos) }));
			said = { action, text: message };
		} catch (e) {
			error = { action, text: String(e).replace(/^Error: /, '') };
		}
	}

	function listen(action: ShortcutAction) {
		error = null;
		said = null;
		awaiting = action;
		saving.active = true;
		shell.pauseShortcuts(true).catch(() => {});
	}

	function stop() {
		awaiting = null;
		saving.active = false;
		shell.pauseShortcuts(false).catch(() => {});
	}

	onDestroy(() => {
		if (awaiting) stop();
	});

	/** Une touche pendant l'enregistrement : prise ici, avant tout le reste. */
	function shortcutKey(e: KeyboardEvent) {
		if (!awaiting) return;
		const action = awaiting;
		e.preventDefault();
		e.stopImmediatePropagation();
		// Échap seul : on n'enregistre rien.
		if (e.key === 'Escape' && !e.ctrlKey && !e.altKey && !e.metaKey && !e.shiftKey) {
			stop();
			return;
		}
		const combo = comboOf(e);
		// Un modificateur seul : on attend la suite.
		if (!combo) return;
		stop();
		if (!e.ctrlKey && !e.altKey && !e.metaKey) {
			error = { action, text: `${display(combo, '+')} needs Ctrl, Alt or Super: without them, it's typing.` };
			return;
		}
		const refusal = notes[combo]?.refused;
		if (refusal) {
			error = { action, text: `${display(combo, '+')} can't be used: ${refusal}.` };
			return;
		}
		const row = rows.find((l) => l.id === action)!;
		if (row.combos.includes(combo)) {
			said = { action, text: `${display(combo, '+')} is already there.` };
			return;
		}
		const other = rows.find((l) => l.id !== action && l.combos.includes(combo));
		if (other) {
			error = {
				action,
				text: `${display(combo, '+')} already opens “${other.name}”. Remove it there first.`
			};
			return;
		}
		const taken = warningFor(combo);
		void save(
			action,
			[...row.combos, combo],
			taken
				? `${display(combo, '+')} added. Heads-up: ${taken}, and Hubio now takes it first.`
				: `${display(combo, '+')} added.`
		);
	}
</script>

<svelte:window onkeydowncapture={shortcutKey} />

{#each groups as group (group.title)}
<section class="flex flex-col gap-1">
	<h2 class="hb-label">{group.title}</h2>
	{#each group.rows as l (l.id)}
		<div class="row">
			<div class="name">{l.name}</div>
			<div class="combos">
				{#each l.combos as c (c)}
					<!-- One we chose needs no warning; one you added might. -->
					{@const taken = l.defaults.includes(c) || l.on_a_page ? undefined : warningFor(c)}
					<span class={['combo', taken && 'taken']} title={taken ? `Also used by apps: ${taken}` : undefined}>
						<span class="touches">
							{#each display(c).split(' ') as t, i (i)}<kbd class="hb-kbd">{t}</kbd>{/each}
						</span>
						<button
							type="button"
							class="remove"
							aria-label={`Remove ${display(c, '+')}`}
							onclick={() =>
								save(
									l.id,
									l.combos.filter((x) => x !== c),
									`${display(c, '+')} removed.`
								)}
						>
							<XIcon class="size-3" color={ink.muted} />
						</button>
					</span>
				{/each}
				{#if awaiting === l.id}
					<button type="button" class="combo listening" onclick={stop}>Press the keys… (Esc cancels)</button>
				{:else}
					<button type="button" class="add" onclick={() => listen(l.id)} title="Add a shortcut">
						<!-- Du texte et non une icône : sous Servo, des SVG identiques
						     redessinés ne s'affichent parfois qu'une fois. -->
						<span aria-hidden="true">+</span>
					</button>
				{/if}
				{#if l.changed}
					<button
						type="button"
						class="reset"
						title={`Back to ${l.defaults.map((d) => display(d, '+')).join(', ')}`}
						onclick={() => save(l.id, null, `${l.name}: default shortcuts are back.`)}
					>
						Reset
					</button>
				{/if}
			</div>
			{#if error?.action === l.id}<p class="note error">{error.text}</p>{/if}
			{#if said?.action === l.id}<p class="note">{said.text}</p>{/if}
			{#if l.combos.length === 0}<p class="note">No shortcut: open it from the top bar.</p>{/if}
		</div>
	{/each}
</section>
{/each}

<section class="flex flex-col gap-2">
	<h2 class="hb-label">Always there</h2>
	<div class="fixes">
		<span><kbd class="hb-kbd">Esc</kbd> closes a web page opened over the rest</span>
		<span><kbd class="hb-kbd">Ctrl</kbd> <kbd class="hb-kbd">Alt</kbd> <kbd class="hb-kbd">Backspace</kbd> quits Hubio's compositor</span>
		<span><kbd class="hb-kbd">Ctrl</kbd> <kbd class="hb-kbd">Alt</kbd> <kbd class="hb-kbd">F1…F12</kbd> switch to a text console</span>
	</div>
</section>

{#if changed}
	<div class="flex gap-2">
		<button
			type="button"
			class="hb-btn"
			onclick={async () => {
				error = null;
				said = null;
				try {
					onchange(await core.setSettings({ shortcuts: {} }));
				} catch (e) {
					error = { action: rows[0].id, text: String(e) };
				}
			}}>Restore all defaults</button
		>
	</div>
{/if}

<style>
	.row {
		display: grid;
		grid-template-columns: 11rem minmax(0, 1fr);
		align-items: center;
		gap: 0.25rem 1rem;
		padding: 0.5rem 0;
		border-top: 1px solid var(--hb-line);
	}
	.name {
		font-size: var(--hb-text-sm);
		color: var(--hb-text);
		font-weight: 500;
	}
	.combos {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0.375rem;
	}
	.combo {
		display: inline-flex;
		align-items: center;
		gap: 0.25rem;
		padding: 0.1875rem 0.25rem 0.1875rem 0.375rem;
		border-radius: var(--hb-radius-sm);
		border: 1px solid var(--hb-line);
		font-size: var(--hb-text-xs, 0.75rem);
		color: var(--hb-text-2);
	}
	.combo.taken {
		border-color: var(--hb-warn);
		background: var(--hb-warn-soft);
	}
	.combo.listening {
		padding: 0.25rem 0.5rem;
		border-color: var(--hb-line-strong);
		background: var(--hb-surface-hover);
		color: var(--hb-text);
		cursor: pointer;
	}
	.touches {
		display: inline-flex;
		gap: 0.1875rem;
	}
	.remove,
	.add {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		border-radius: 0.3rem;
		cursor: pointer;
	}
	.remove {
		width: 1rem;
		height: 1rem;
	}
	.add {
		width: 1.5rem;
		height: 1.5rem;
		border: 1px dashed var(--hb-line-strong);
		color: var(--hb-text-2);
		font-size: var(--hb-text-sm);
		line-height: 1.25;
	}
	.reset {
		padding: 0.1875rem 0.375rem;
		border-radius: 0.3rem;
		font-size: var(--hb-text-xs, 0.75rem);
		color: var(--hb-text-2);
		cursor: pointer;
	}
	.reset:hover {
		background: var(--hb-surface-hover);
		color: var(--hb-text);
	}
	.remove:hover,
	.add:hover {
		background: var(--hb-surface-hover);
	}
	.note {
		grid-column: 2;
		margin: 0;
		font-size: var(--hb-text-xs, 0.75rem);
		color: var(--hb-text-2);
	}
	.note.error {
		color: var(--hb-danger);
	}
	.fixes {
		display: flex;
		flex-direction: column;
		gap: 0.375rem;
		font-size: var(--hb-text-sm);
		color: var(--hb-text-2);
	}
</style>

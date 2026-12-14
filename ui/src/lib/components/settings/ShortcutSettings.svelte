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
		afficher,
		comboDe,
		enregistrement,
		type ShortcutAction,
		type ShortcutRow
	} from '#lib/raccourcis.svelte.js';
	import { ink } from '#lib/palette.js';
	import XIcon from '@lucide/svelte/icons/x';

	let { settings, onchange }: { settings: Settings; onchange: (s: Settings) => void } = $props();

	const lignes: ShortcutRow[] = $derived(settings.shortcuts?.actions ?? []);
	const notes = $derived(settings.shortcuts?.notes ?? {});
	const changees = $derived(lignes.some((l) => l.changed));

	/** L'action qui attend une touche, et ce que l'éditeur en dit. */
	let attend: ShortcutAction | null = $state(null);
	let erreur = $state<{ action: ShortcutAction; texte: string } | null>(null);
	let dit = $state<{ action: ShortcutAction; texte: string } | null>(null);

	/** Ce que les apps font déjà de cette combinaison, s'il y a lieu. */
	function avertissement(combo: string): string | undefined {
		return notes[combo]?.warning;
	}

	/** Les choix à envoyer : chaque action changée et ses combinaisons. */
	function choix(action: ShortcutAction, combos: string[] | null): Record<string, string[]> {
		const out: Record<string, string[]> = {};
		for (const l of lignes) {
			if (l.id === action) {
				if (combos) out[l.id] = combos;
			} else if (l.changed) {
				out[l.id] = l.combos;
			}
		}
		return out;
	}

	async function enregistrer(action: ShortcutAction, combos: string[] | null, message: string) {
		erreur = null;
		dit = null;
		try {
			onchange(await core.setSettings({ shortcuts: choix(action, combos) }));
			dit = { action, texte: message };
		} catch (e) {
			erreur = { action, texte: String(e).replace(/^Error: /, '') };
		}
	}

	function ecouter(action: ShortcutAction) {
		erreur = null;
		dit = null;
		attend = action;
		enregistrement.actif = true;
		shell.pauseShortcuts(true).catch(() => {});
	}

	function arreter() {
		attend = null;
		enregistrement.actif = false;
		shell.pauseShortcuts(false).catch(() => {});
	}

	onDestroy(() => {
		if (attend) arreter();
	});

	/** Une touche pendant l'enregistrement : prise ici, avant tout le reste. */
	function touche(e: KeyboardEvent) {
		if (!attend) return;
		const action = attend;
		e.preventDefault();
		e.stopImmediatePropagation();
		// Échap seul : on n'enregistre rien.
		if (e.key === 'Escape' && !e.ctrlKey && !e.altKey && !e.metaKey && !e.shiftKey) {
			arreter();
			return;
		}
		const combo = comboDe(e);
		// Un modificateur seul : on attend la suite.
		if (!combo) return;
		arreter();
		if (!e.ctrlKey && !e.altKey && !e.metaKey) {
			erreur = { action, texte: `${afficher(combo, '+')} needs Ctrl, Alt or Super: without them, it's typing.` };
			return;
		}
		const refus = notes[combo]?.refused;
		if (refus) {
			erreur = { action, texte: `${afficher(combo, '+')} can't be used: ${refus}.` };
			return;
		}
		const ligne = lignes.find((l) => l.id === action)!;
		if (ligne.combos.includes(combo)) {
			dit = { action, texte: `${afficher(combo, '+')} is already there.` };
			return;
		}
		const autre = lignes.find((l) => l.id !== action && l.combos.includes(combo));
		if (autre) {
			erreur = {
				action,
				texte: `${afficher(combo, '+')} already opens “${autre.name}”. Remove it there first.`
			};
			return;
		}
		const prise = avertissement(combo);
		void enregistrer(
			action,
			[...ligne.combos, combo],
			prise
				? `${afficher(combo, '+')} added. Heads-up: ${prise}, and Hubio now takes it first.`
				: `${afficher(combo, '+')} added.`
		);
	}
</script>

<svelte:window onkeydowncapture={touche} />

<section class="flex flex-col gap-1">
	{#each lignes as l (l.id)}
		<div class="ligne">
			<div class="nom">{l.name}</div>
			<div class="combos">
				{#each l.combos as c (c)}
					{@const prise = avertissement(c)}
					<span class={['combo', prise && 'prise']} title={prise ? `Also used by apps: ${prise}` : undefined}>
						<span class="touches">
							{#each afficher(c).split(' ') as t, i (i)}<kbd class="hb-kbd">{t}</kbd>{/each}
						</span>
						<button
							type="button"
							class="retirer"
							aria-label={`Remove ${afficher(c, '+')}`}
							onclick={() =>
								enregistrer(
									l.id,
									l.combos.filter((x) => x !== c),
									`${afficher(c, '+')} removed.`
								)}
						>
							<XIcon class="size-3" color={ink.muted} />
						</button>
					</span>
				{/each}
				{#if attend === l.id}
					<button type="button" class="combo ecoute" onclick={arreter}>Press the keys… (Esc cancels)</button>
				{:else}
					<button type="button" class="ajouter" onclick={() => ecouter(l.id)} title="Add a shortcut">
						<!-- Du texte et non une icône : sous Servo, des SVG identiques
						     redessinés ne s'affichent parfois qu'une fois. -->
						<span aria-hidden="true">+</span>
					</button>
				{/if}
				{#if l.changed}
					<button
						type="button"
						class="remettre"
						title={`Back to ${l.defaults.map((d) => afficher(d, '+')).join(', ')}`}
						onclick={() => enregistrer(l.id, null, `${l.name}: default shortcuts are back.`)}
					>
						Reset
					</button>
				{/if}
			</div>
			{#if erreur?.action === l.id}<p class="note erreur">{erreur.texte}</p>{/if}
			{#if dit?.action === l.id}<p class="note">{dit.texte}</p>{/if}
			{#if l.combos.length === 0}<p class="note">No shortcut: open it from the top bar.</p>{/if}
		</div>
	{/each}
</section>

<section class="flex flex-col gap-2">
	<h2 class="hb-label">Always there</h2>
	<div class="fixes">
		<span><kbd class="hb-kbd">Esc</kbd> closes a web page opened over the rest</span>
		<span><kbd class="hb-kbd">Ctrl</kbd> <kbd class="hb-kbd">Alt</kbd> <kbd class="hb-kbd">Backspace</kbd> quits Hubio's compositor</span>
		<span><kbd class="hb-kbd">Ctrl</kbd> <kbd class="hb-kbd">Alt</kbd> <kbd class="hb-kbd">F1…F12</kbd> switch to a text console</span>
	</div>
</section>

{#if changees}
	<div class="flex gap-2">
		<button
			type="button"
			class="hb-btn"
			onclick={async () => {
				erreur = null;
				dit = null;
				try {
					onchange(await core.setSettings({ shortcuts: {} }));
				} catch (e) {
					erreur = { action: lignes[0].id, texte: String(e) };
				}
			}}>Restore all defaults</button
		>
	</div>
{/if}

<style>
	.ligne {
		display: grid;
		grid-template-columns: 11rem minmax(0, 1fr);
		align-items: center;
		gap: 0.25rem 1rem;
		padding: 0.5rem 0;
		border-top: 1px solid var(--hb-line);
	}
	.nom {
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
	.combo.prise {
		border-color: var(--hb-warn);
		background: var(--hb-warn-soft);
	}
	.combo.ecoute {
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
	.retirer,
	.ajouter {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		border-radius: 0.3rem;
		cursor: pointer;
	}
	.retirer {
		width: 1rem;
		height: 1rem;
	}
	.ajouter {
		width: 1.5rem;
		height: 1.5rem;
		border: 1px dashed var(--hb-line-strong);
		color: var(--hb-text-2);
		font-size: var(--hb-text-sm);
		line-height: 1.25;
	}
	.remettre {
		padding: 0.1875rem 0.375rem;
		border-radius: 0.3rem;
		font-size: var(--hb-text-xs, 0.75rem);
		color: var(--hb-text-2);
		cursor: pointer;
	}
	.remettre:hover {
		background: var(--hb-surface-hover);
		color: var(--hb-text);
	}
	.retirer:hover,
	.ajouter:hover {
		background: var(--hb-surface-hover);
	}
	.note {
		grid-column: 2;
		margin: 0;
		font-size: var(--hb-text-xs, 0.75rem);
		color: var(--hb-text-2);
	}
	.note.erreur {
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

<script lang="ts">
	// Put something in a hub: a file, an app, an agent, or tag a note (it is
	// not moved: the hub's Notes view shows it). Opens at the top of the hub
	// page, from the breadcrumb's tab menu ("Put something here").
	import type { Component } from '#lib';
	import type { HubMember } from '#lib/hubs.js';

	let {
		components,
		onadd,
		onclose
	}: {
		/** The installed apps and agents. */
		components: Component[];
		/** Adds a member; returns an error message, or nothing. */
		onadd: (m: HubMember) => Promise<string | void>;
		onclose: () => void;
	} = $props();

	let kind: HubMember['kind'] = $state('note');
	let target = $state('');
	let error = $state('');
	const apps = $derived(components.filter((c) => c.kind === 'app'));
	const agents = $derived(components.filter((c) => c.kind === 'agent'));

	async function add(event: SubmitEvent) {
		event.preventDefault();
		const t = target.trim();
		if (!t) return;
		error = (await onadd({ kind, target: t })) ?? '';
		if (!error) {
			target = '';
			onclose();
		}
	}

	function setKind(k: HubMember['kind']) {
		kind = k;
		target = k === 'app' ? (apps[0]?.id ?? '') : k === 'agent' ? (agents[0]?.id ?? '') : '';
		error = '';
	}
</script>

	<form class="add" onsubmit={add}>
		<div class="kinds" role="radiogroup" aria-label="What to add">
			{#each [['note', 'Tag a note'], ['file', 'A file or folder'], ['app', 'An app'], ['agent', 'An agent']] as [k, label] (k)}
				<button type="button" class={['hb-chip', kind === k && 'accent']} role="radio" aria-checked={kind === k} onclick={() => setKind(k as HubMember['kind'])}>{label}</button>
			{/each}
		</div>
		{#if kind === 'app'}
			<select class="hb-input" bind:value={target} aria-label="The app">
				{#each apps as a (a.id)}<option value={a.id}>{a.name}</option>{/each}
			</select>
		{:else if kind === 'agent'}
			<select class="hb-input" bind:value={target} aria-label="The agent">
				{#each agents as a (a.id)}<option value={a.id}>{a.name}</option>{/each}
			</select>
		{:else}
			<input
				class="hb-input"
				bind:value={target}
				placeholder={kind === 'note' ? '~/Documents/Notes/Lisbon.md' : '~/Documents/Lisbon'}
				aria-label="The path, under ~"
				autocomplete="off"
			/>
		{/if}
		<button type="submit" class="hb-btn primary" disabled={!target.trim()}>{kind === 'note' ? 'Tag' : 'Add here'}</button>
		<button type="button" class="hb-btn quiet" onclick={onclose}>Cancel</button>
		<p class="hb-hint help">
			{#if kind === 'note'}
				The note gets this hub's tag and shows in the hub's Notes view. A note can be in several hubs.
			{:else}
				It's only a link: nothing is moved or copied. A file lives in one hub only.
			{/if}
		</p>
		{#if error}<p class="hb-error help">{error}</p>{/if}
	</form>

<style>
	.add {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0.5rem;
		flex: none;
		padding: 0.75rem 1rem;
		border-bottom: 1px solid var(--hb-line);
		background: var(--hb-panel);
	}
	.add .hb-input {
		width: 22rem;
		max-width: 100%;
	}
	.kinds {
		display: flex;
		gap: 0.375rem;
		margin-right: 0.5rem;
	}
	.kinds .hb-chip {
		height: 1.75rem;
		padding: 0 0.625rem;
		border: 0;
		font-family: inherit;
		cursor: pointer;
	}
	.help {
		flex-basis: 100%;
	}
</style>

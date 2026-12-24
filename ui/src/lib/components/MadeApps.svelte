<script lang="ts">
	// The apps a thread made, under its line in the chat: one click opens the
	// one just asked for, instead of looking for it among the apps.
	import { resolve } from '$app/paths';
	import { core, type AppInfo, type Task } from '#lib';
	import { memo } from '#lib/memo.js';
	import { session } from '#lib/session.svelte.js';
	import AppIcon from './home/AppIcon.svelte';

	let { task }: { task: Task } = $props();

	const made = () => memo.apps.filter((a) => a.task === task.id);
	let apps = $state.raw<AppInfo[]>([]);
	const over = $derived(task.state === 'done');
	$effect(() => {
		if (!over) return;
		const known = made();
		apps = known;
		if (known.length) return;
		core.listApps().then((all) => {
			memo.apps = all;
			apps = made();
		}, () => {});
	});
</script>

{#each apps as app (app.id)}
	<a
		class="made"
		href={resolve('/app') + '?id=' + encodeURIComponent(app.id)}
		onclick={() => session.modal && session.closeWithoutReturn()}
	>
		{#if app.icon}<img src={app.icon} alt="" />{:else}<AppIcon id={app.id} kind="app" size="sm" />{/if}
		<span class="text">
			<span class="name">{app.name}</span>
			{#if app.description}<span class="what">{app.description}</span>{/if}
		</span>
		<span class="hb-btn primary">Open</span>
	</a>
{/each}

<style>
	.made {
		display: flex;
		align-items: center;
		gap: 0.75rem;
		width: 100%;
		max-width: 26rem;
		margin: 0.5rem 0 0.5rem 1.375rem;
		padding: 0.625rem 0.75rem;
		border: 1px solid var(--hb-line);
		border-radius: var(--hb-radius-md);
		background: var(--hb-surface);
		color: inherit;
		text-decoration: none;
		transition: border-color var(--hb-motion-1) var(--hb-ease-out);
	}
	.made:hover,
	.made:focus-visible {
		border-color: var(--hb-accent);
		outline: none;
	}
	img {
		width: 2rem;
		height: 2rem;
		border-radius: 0.5rem;
	}
	.text {
		display: flex;
		flex: 1;
		flex-direction: column;
		min-width: 0;
	}
	.name,
	.what {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.name {
		font-weight: 600;
	}
	.what {
		font-size: var(--hb-text-sm);
		color: var(--hb-text-3);
	}
</style>

<script lang="ts">
	// Under a reply of Hubio that offered to fill a form (web_form_offer):
	// the list for that page, if it is still open. The values come from the
	// core, never from the reply.
	import { onMount } from 'svelte';
	import { shell } from '#lib';
	import { WebFormFiller } from '#lib/web-form.svelte.js';
	import WebForm from './WebForm.svelte';

	let { page }: { page: string } = $props();
	const form = new WebFormFiller();
	let gone = $state(false);

	/** The page's view, now: it may have gone elsewhere, or closed. */
	async function follow() {
		const w = await shell.windows().catch(() => null);
		const view = w?.windows.find((v) => v.web?.page === page);
		gone = !view?.web?.url;
		if (!view?.web?.url || view.web.loading) return;
		if (form.view !== view.id || form.url !== view.web.url || form.load !== view.web.loads) {
			form.reset(view.id, view.web.url, view.web.loads);
			form.asked = true;
		}
		if (!form.done) await form.scan();
	}
	onMount(() => {
		follow();
		const timer = setInterval(follow, 2500);
		return () => clearInterval(timer);
	});
</script>

{#if gone}
	<p class="gone">The page is no longer open.</p>
{:else}
	<div class="offer"><WebForm {form} /></div>
{/if}

<style>
	.offer {
		width: 100%;
		max-width: 22rem;
	}
	.gone {
		margin: 0;
		font-size: var(--hb-text-sm);
		color: var(--hb-text-3);
	}
</style>

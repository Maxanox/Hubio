<script lang="ts">
	// Home's Web tab (lot W6, docs/web.md): the Web pages that belong to no
	// hub, like Dia's "temp" profile. The same Web tab as a hub's, for the
	// hub "" (no hub): its groups can become hubs, its pages move to one.
	import HubWeb from '#lib/components/hub/HubWeb.svelte';
	import { shell } from '#lib';
	import { parametres } from '#lib/navigation.js';

	let stage: HTMLElement | undefined = $state();
	const askedPage = $derived(parametres().get('page'));

	/** The shell draws the page in the stage: it must know where. */
	function declare() {
		if (!stage) return;
		const r = stage.getBoundingClientRect();
		if (r.width > 0 && r.height > 0)
			shell.viewport({ x: r.x, y: r.y, width: r.width, height: r.height }).catch(() => {});
	}
	$effect(() => {
		const el = stage;
		if (!el) return;
		declare();
		const observer = new ResizeObserver(declare);
		observer.observe(el);
		return () => observer.disconnect();
	});
</script>

<svelte:window onresize={declare} />

<div class="home-web">
	<HubWeb hubId="" hubName="Home" {askedPage} bind:stage />
</div>

<style>
	.home-web {
		display: grid;
		grid-template-columns: minmax(0, 1fr);
		height: 100%;
		min-height: 0;
		overflow: hidden;
	}
</style>

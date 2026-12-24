<script lang="ts">
	// The mark of a site: its own icon once the shell has it (sites shown in a
	// Web tab), its first letter on a stable colour until then.
	import { windows } from '#lib/floating.svelte.js';

	let { host }: { host: string } = $props();

	/** The icon of that host, or of another of the site. */
	const from = $derived(
		windows.icons[host] ? host : (Object.keys(windows.icons).find((h) => h.endsWith('.' + host)) ?? host)
	);
	const version = $derived(windows.icons[from]);
	const name = $derived(host.replace(/^www\./, ''));
	const tint = $derived.by(() => {
		let h = 0;
		for (const c of name) h = (h * 31 + c.charCodeAt(0)) % 360;
		return `hsl(${h} 55% 46%)`;
	});
</script>

{#if version}
	<span class="mark"><img src="hubio://shell/site_icon?host={encodeURIComponent(from)}&v={version}" alt="" /></span>
{:else}
	<span class="mark letter" style:background={tint}>{(name[0] ?? '?').toUpperCase()}</span>
{/if}

<style>
	.mark {
		display: grid;
		place-items: center;
		flex: none;
		width: 1.125rem;
		height: 1.125rem;
		border-radius: 0.3125rem;
		overflow: hidden;
	}
	img {
		width: 1rem;
		height: 1rem;
	}
	.letter {
		color: var(--hb-text-strong);
		font-size: 0.625rem;
		font-weight: 600;
	}
</style>

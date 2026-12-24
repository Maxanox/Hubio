<script lang="ts">
	import type { LayoutProps } from './$types';
	import { page } from '$app/state';
	import Frame from '#lib/components/Frame.svelte';
	import '../app.css';

	let { children }: LayoutProps = $props();
</script>

<!-- The page of a widget draft is drawn out of sight, for its picture only:
     no bar, no poll, nothing that would touch the pages on screen. -->
{#if page.route.id === '/draft'}
	{@render children()}
{:else}
	<Frame {children} />
{/if}

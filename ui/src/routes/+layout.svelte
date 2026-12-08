<script lang="ts">
	import type { LayoutProps } from './$types';
	import '#lib/hubio.css';

	let { children }: LayoutProps = $props();
</script>

{@render children()}

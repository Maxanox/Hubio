<script lang="ts">
	import type { LayoutProps } from './$types';
	import { activerCompatServo } from '#lib/servo-compat.js';
	import '../app.css';

	let { children }: LayoutProps = $props();

	$effect(() => activerCompatServo());
</script>

{@render children()}

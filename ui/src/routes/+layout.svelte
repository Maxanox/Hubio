<script lang="ts">
	import type { LayoutProps } from './$types';
	import { couleurIcones } from '#lib/servo-compat.js';
	import '../app.css';

	let { children }: LayoutProps = $props();

	// Sous Servo, les icônes prennent par défaut la couleur du texte du thème.
	couleurIcones('foreground');
</script>

{@render children()}

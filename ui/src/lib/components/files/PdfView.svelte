<script lang="ts">
	import type { FileEntry } from '#lib';
	import FileIcon from './FileIcon.svelte';
	let { entry }: { entry: FileEntry; whole?: boolean } = $props();
</script>

<div class="big"><FileIcon {entry} size="lg" /></div>

<style>
	.big {
		height: 7rem;
	}
</style>

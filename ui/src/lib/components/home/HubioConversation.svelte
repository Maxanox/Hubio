<script lang="ts">
	// La conversation avec Hubio hors de l'accueil et des hubs (galerie des
	// apps, app ouverte seule) : la même que celle de l'accueil (#lib/session),
	// dépliée au-dessus de la barre d'intention dès qu'on y met le curseur.
	// Montée par le layout, pas par les pages : passer de la galerie à une app
	// ne la recrée pas (le curseur, le défilement et le texte tapé restent).
	import { onMount } from 'svelte';
	import { core, shell, type Resolution } from '#lib';
	import { session } from '#lib/session.svelte.js';
	import HubConversation from '../hub/HubConversation.svelte';
	import ThreadDetail from './ThreadDetail.svelte';

	let {
		side = false
	}: {
		/** Dépliée, la conversation se range en colonne à droite (une app est
		 *  affichée par-dessus la zone centrale : un panneau flottant passerait dessous). */
		side?: boolean;
	} = $props();

	let conversation: HubConversation | undefined = $state();
	onMount(() => {
		session.focus = () => conversation?.focus();
		return () => (session.focus = () => {});
	});

	/** Le thread ouvert par-dessus la page. */
	let ouvert: number | null = $state(null);
	const tache = $derived(session.tasks.find((t) => t.id === ouvert));

	async function voirThread(id: number) {
		// Le détail s'ouvre par-dessus la page : l'app du premier plan lui laisse la place.
		if (side) await shell.home().catch(() => {});
		ouvert = id;
	}

	async function resoudre(request: number, decision: Resolution) {
		await core.resolve(request, decision).catch((e) => (session.erreur = (e as Error).message));
		session.rafraichir();
	}
</script>

<HubConversation
	bind:this={conversation}
	bind:texte={session.brouillon}
	general
	hubName=""
	exchanges={session.exchanges}
	available={!!session.hubio}
	open={session.ouverte}
	pinned={side && session.ouverte}
	waiting={session.attendent}
	accords={session.pending}
	agentName={session.nom}
	onsend={session.demander}
	onthread={voirThread}
	onresolve={resoudre}
	onopen={() => (session.ouverte = true)}
	onclose={() => (session.ouverte = false)}
	onpin={() => {}}
	oncommand={session.commande}
	onstop={session.arreter}
	modele={session.modele}
	centre={session.centre}
/>

{#if tache}
	<ThreadDetail
		task={tache}
		pending={session.pending}
		agentName={session.nom}
		onclose={() => (ouvert = null)}
		onopen={(id) => (ouvert = id)}
		onchange={() => session.rafraichir()}
	/>
{/if}

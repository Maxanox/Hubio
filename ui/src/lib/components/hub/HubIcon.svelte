<script lang="ts" module>
	// L'icône d'un hub : comme celle d'une app (carré teinté, icône Phosphor
	// en deux tons de la même teinte, docs/icons.md), l'icône tirée de quelques mots du nom, la teinte de
	// l'identifiant. Mêmes précautions Servo qu'AppIcon : couleur lue une
	// fois, un numéro par exemplaire, une taille = une classe.
	import { hubTint } from '#lib/palette.svelte.js';
	import { abouts } from '#lib/hub-about.js';
	import type { IconComponent } from '#lib/icon.js';
	import StackIcon from 'phosphor-svelte/lib/StackIcon';
	import AirplaneTiltIcon from 'phosphor-svelte/lib/AirplaneTiltIcon';
	import MusicNotesIcon from 'phosphor-svelte/lib/MusicNotesIcon';
	import CoffeeIcon from 'phosphor-svelte/lib/CoffeeIcon';
	import StorefrontIcon from 'phosphor-svelte/lib/StorefrontIcon';
	import CookingPotIcon from 'phosphor-svelte/lib/CookingPotIcon';
	import PottedPlantIcon from 'phosphor-svelte/lib/PottedPlantIcon';
	import PawPrintIcon from 'phosphor-svelte/lib/PawPrintIcon';
	import CarIcon from 'phosphor-svelte/lib/CarIcon';
	import CameraIcon from 'phosphor-svelte/lib/CameraIcon';
	import GameControllerIcon from 'phosphor-svelte/lib/GameControllerIcon';
	import FilmSlateIcon from 'phosphor-svelte/lib/FilmSlateIcon';
	import BarbellIcon from 'phosphor-svelte/lib/BarbellIcon';
	import BabyIcon from 'phosphor-svelte/lib/BabyIcon';
	import HammerIcon from 'phosphor-svelte/lib/HammerIcon';
	import FlaskIcon from 'phosphor-svelte/lib/FlaskIcon';
	import PaletteIcon from 'phosphor-svelte/lib/PaletteIcon';
	import BriefcaseIcon from 'phosphor-svelte/lib/BriefcaseIcon';
	import HouseLineIcon from 'phosphor-svelte/lib/HouseLineIcon';
	import CodeIcon from 'phosphor-svelte/lib/CodeIcon';
	import GraduationCapIcon from 'phosphor-svelte/lib/GraduationCapIcon';
	import HeartbeatIcon from 'phosphor-svelte/lib/HeartbeatIcon';
	import BankIcon from 'phosphor-svelte/lib/BankIcon';
	import PiggyBankIcon from 'phosphor-svelte/lib/PiggyBankIcon';
	import ReceiptIcon from 'phosphor-svelte/lib/ReceiptIcon';
	import ShoppingCartIcon from 'phosphor-svelte/lib/ShoppingCartIcon';
	import ConfettiIcon from 'phosphor-svelte/lib/ConfettiIcon';
	import CalendarDotsIcon from 'phosphor-svelte/lib/CalendarDotsIcon';
	import BookOpenIcon from 'phosphor-svelte/lib/BookOpenIcon';
	import UsersThreeIcon from 'phosphor-svelte/lib/UsersThreeIcon';

	// The first line that fits wins: the precise subjects before the broad ones.
	const words: [RegExp, IconComponent][] = [
		[/travel|trip|holiday|vacation|weekend|flight|voyage|vacances|séjour|sejour|week-end/i, AirplaneTiltIcon],
		[/music|guitar|piano|violin|song|\bband\b|album|playlist|musique|chanson|concert|chor(?:ale|us|oir)|\bch(?:oir|œur|oeur)\b|orchestr/i, MusicNotesIcon],
		[/caf[eé]|coffee|barista/i, CoffeeIcon],
		[/\bshop\b|\bstore\b|boutique|magasin/i, StorefrontIcon],
		[/cook|recipe|food|kitchen|meal|cuisine|recette|repas/i, CookingPotIcon],
		[/garden|plant|jardin|potager/i, PottedPlantIcon],
		[/\b(?:cats?|dogs?|pets?|chats?|chiens?|vets?)\b|pupp(?:y|ies)|kitten|chiot|chaton|animal|animaux/i, PawPrintIcon],
		[/\b(?:cars?|motorbikes?|voitures?|motos?|garage|scooter|v[ée]los?|bikes?)\b/i, CarIcon],
		[/photo|camera|caméra/i, CameraIcon],
		[/game|gaming|jeux?|console/i, GameControllerIcon],
		[/film|movie|video|series|cinéma|cinema|série/i, FilmSlateIcon],
		[/sport|gym|fitness|workout|training|muscu|marathon|running/i, BarbellIcon],
		[/baby|bébé|bebe|birth|naissance/i, BabyIcon],
		[/renovation|diy|workshop|repair|bricolage|travaux|atelier/i, HammerIcon],
		[/research|science|\blab\b|experiment|recherche|expérience/i, FlaskIcon],
		[/design|\barts?\b|drawing|painting|brand|dessin|peinture|graphisme/i, PaletteIcon],
		[/client|freelance|quote|work|job|mission|devis|travail|boulot/i, BriefcaseIcon],
		[/home|house|flat|apartment|moving|maison|appart|logement|déménag|demenag/i, HouseLineIcon],
		[/project|code|dev|hubio|app|projet|appli/i, CodeIcon],
		[/\bclass|\bcourse|school|lesson|university|\bexams?\b|student|partiels?\b|licence|universit|étudiant|révision|study|studies|thesis|internship|cours|école|ecole|études|etudes|stage|thèse|these/i, GraduationCapIcon],
		[/health|doctor|medic|santé|sante|médec|medec/i, HeartbeatIcon],
		[/tax|bank|admin|paperwork|impôt|impot|banque|papiers/i, BankIcon],
		[/saving|money|épargne|epargne|argent/i, PiggyBankIcon],
		[/invoice|bill|budget|accounting|expense|facture|compta|dépense|depense/i, ReceiptIcon],
		[/shopping|groceries|courses|achats/i, ShoppingCartIcon],
		[/wedding|party|birthday|mariage|fête|fete|anniversaire/i, ConfettiIcon],
		[/calendar|agenda|planning|event|événement|evenement/i, CalendarDotsIcon],
		[/reading|book|writing|novel|lecture|livre|écriture|ecriture|roman/i, BookOpenIcon],
		[/family|friends|club|team|famille|amis|association|équipe|equipe/i, UsersThreeIcon]
	];

	let number = 0;

	/** By its name, else by what its description says it is for. */
	const iconOf = (id: string, name: string): IconComponent => {
		const of = (text: string) => words.find(([re]) => re.test(text))?.[1];
		return of(name) ?? of(abouts.get(id) ?? '') ?? StackIcon;
	};

	/** L'icône et la couleur d'un hub, pour qui l'affiche sans le carré (une pastille). */
	export function hubIcon(id: string, name: string): { icon: IconComponent; color: string } {
		return {
			icon: iconOf(id, name),
			color: `rgb(${hubTint(id).join(', ')})`
		};
	}
</script>

<script lang="ts">
	let { id, name, size = 'md', deep = false }: { id: string; name: string; size?: 'md' | 'sm' | 'xs'; deep?: boolean } = $props();
	const Icon = $derived(iconOf(id, name));
	const rgb = $derived(hubTint(id).join(', '));
	const n = ++number;
	const sizeClass = { md: 'size-5', sm: 'size-3.5', xs: 'size-3' } as const;
</script>

<span class={['icon', size]} style:background="rgba({rgb}, 0.14)" style:border-color="rgba({rgb}, 0.2)">
	<Icon class={sizeClass[size]} color="rgb({rgb})" weight="duotone" data-n={n} />
</span>

<style>
	.icon {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		flex: none;
		border: 1px solid transparent;
	}
	.md {
		width: 2.75rem;
		height: 2.75rem;
		border-radius: var(--hb-radius-md);
	}
	.sm {
		width: 1.5rem;
		height: 1.5rem;
		border-radius: 0.4rem;
	}
	/* In a line of text. */
	.xs {
		width: 1.125rem;
		height: 1.125rem;
		border-radius: 0.3rem;
	}
</style>

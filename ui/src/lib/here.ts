// Le contexte de la page à l'écran, tel que Hubio le voit quand on l'ouvre
// par-dessus (Super+K) : les pastilles au-dessus de son champ, ce que ses
// propositions et la carte des threads mettent en avant (« Here »), et le hub
// où vont les demandes faites là. La page le pose dans `session.here` et
// l'efface en partant.

import type { Chip } from './components/modal/ContextChips.svelte';

/** Une ressource de la page (un doc, un fichier d'un hub) qu'on peut ouvrir sur place. */
export interface ThingHere {
	key: string;
	name: string;
	objectKind: 'doc' | 'file' | 'app' | 'view';
}

export interface Here {
	/** Le nom de la page (« Lisbon trip »), pour « Here · … ». */
	name: string;
	/** Le hub ouvert : les demandes y vont, ses threads sont « ici ». */
	hub?: string;
	chips: Chip[];
	/** Ce que la page contient, proposé en premier. */
	things?: ThingHere[];
	/** Ouvre une de ces choses sur place (l'onglet du hub). */
	open?: (key: string) => void;
}

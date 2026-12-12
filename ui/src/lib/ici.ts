// Le contexte de la page à l'écran, tel que Hubio le voit quand on l'ouvre
// par-dessus (Super+K) : les pastilles au-dessus de son champ, ce que ses
// propositions et la carte des threads mettent en avant (« Here »), et le hub
// où vont les demandes faites là. La page le pose dans `session.ici` et
// l'efface en partant.

import type { Pastille } from './components/modal/PastillesContexte.svelte';

/** Une ressource de la page (une note, un fichier d'un hub) qu'on peut ouvrir sur place. */
export interface ChoseIci {
	cle: string;
	nom: string;
	genre: 'note' | 'file' | 'app' | 'view';
}

export interface Ici {
	/** Le nom de la page (« Lisbon trip »), pour « Here · … ». */
	nom: string;
	/** Le hub ouvert : les demandes y vont, ses threads sont « ici ». */
	hub?: string;
	pastilles: Pastille[];
	/** Ce que la page contient, proposé en premier. */
	choses?: ChoseIci[];
	/** Ouvre une de ces choses sur place (l'onglet du hub). */
	ouvrir?: (cle: string) => void;
}

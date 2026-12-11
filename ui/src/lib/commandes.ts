// Les commandes d'une conversation avec Hubio : un message qui commence par
// « / » n'est pas envoyé à l'agent, c'est l'interface qui agit. Le menu des
// commandes s'ouvre en tapant « / » (#lib/mentions.ts). La liste est courte
// et fermée : une commande est une action de l'utilisateur, pas un texte que
// l'agent interprète.

export interface Commande {
	nom: string;
	description: string;
}

export const COMMANDES: Commande[] = [
	{ nom: 'clear', description: 'Efface cette conversation (Hubio repart de zéro)' },
	{ nom: 'stop', description: 'Arrête la réponse en cours' }
];

/** La commande d'un message (« /clear »), s'il en est une ; `connue` dit si elle existe. */
export function lireCommande(texte: string): { nom: string; connue: boolean } | null {
	const m = /^\/([a-zA-Z][\w-]*)\s*$/.exec(texte.trim());
	if (!m) return null;
	const nom = m[1].toLowerCase();
	return { nom, connue: COMMANDES.some((c) => c.nom === nom) };
}

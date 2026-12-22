// Les commandes d'une conversation avec Hubio : un message qui commence par
// « / » n'est pas envoyé à l'agent, c'est l'interface qui agit. Le menu des
// commandes s'ouvre en tapant « / » (#lib/mentions.ts). La liste est courte
// et fermée : une commande est une action de l'utilisateur, pas un texte que
// l'agent interprète.

export interface Command {
	name: string;
	description: string;
}

export const COMMANDS: Command[] = [
	{ name: 'clear', description: 'Clear this conversation (Hubio starts over)' },
	{ name: 'stop', description: 'Stop the current reply' }
];

/** La commande d'un message (« /clear »), s'il en est une ; `known` dit si elle existe. */
export function parseCommand(text: string): { name: string; known: boolean } | null {
	const m = /^\/([a-zA-Z][\w-]*)\s*$/.exec(text.trim());
	if (!m) return null;
	const name = m[1].toLowerCase();
	return { name, known: COMMANDS.some((c) => c.name === name) };
}

// Ce qu'un agent a fait, lisible : une ligne par entrée de l'audit
// (`thread_activity`, décision 31). L'audit garde tout, en JSON chaîné ;
// ici on n'en tire que ce qu'une personne veut savoir : qui, quoi, la
// décision. L'entrée brute reste à côté pour qui veut le détail.
import type { AuditEntry } from './core.js';

export interface LigneJournal {
	seq: number;
	heure: string;
	texte: string;
	/** Un complément court (chemin, raison, modèle). */
	detail?: string;
	ton?: 'ok' | 'attention' | 'danger';
}

const court = (s: unknown, n = 90) => {
	const t = String(s ?? '').replace(/\s+/g, ' ').trim();
	return t.length > n ? t.slice(0, n - 1) + '…' : t;
};

/** Les chemins ou cibles d'une capability (`fs:~/x:write` → `~/x`). */
const cibles = (caps: unknown) =>
	Array.isArray(caps)
		? caps
				.map((c) => String(c).split(':').slice(1, -1).join(':'))
				.filter((c) => c && c !== '*')
				.join(', ')
		: '';

export function decrire(e: AuditEntry, nom: (id?: string) => string | undefined): LigneJournal {
	const ev = e.event as Record<string, any>;
	const heure = new Date(e.ts_ms).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', second: '2-digit' });
	const qui = e.actor === 'user' ? 'You' : e.actor === 'core' ? 'Hubio OS' : (nom(e.actor) ?? e.actor);
	const l = (texte: string, detail?: string, ton?: LigneJournal['ton']): LigneJournal => ({
		seq: e.seq,
		heure,
		texte,
		detail: detail || undefined,
		ton
	});
	switch (ev.type) {
		case 'task_created':
			return l(
				ev.follows !== undefined ? `${qui} wrote in the thread` : ev.parent !== undefined ? `${qui} started the thread` : `${qui} asked`,
				court(ev.description)
			);
		case 'model_invoked': {
			const o = ev.outcome ?? {};
			if (o.error) return l(`${qui} couldn't reach the model`, court(o.error), 'danger');
			return l(`${qui} thought`, [o.model, o.location, ev.tokens ? `${ev.tokens} tokens` : ''].filter(Boolean).join(' · '));
		}
		case 'model_denied':
			return l(`${qui} wasn't allowed to call the model`, court(ev.reason), 'danger');
		case 'tool_called':
			return l(`${qui} used ${ev.tool}`, [cibles(ev.capabilities), court(ev.reason, 60)].filter(Boolean).join(' · '));
		case 'tool_rejected':
			return l(`${qui} couldn't use ${ev.tool}`, court(ev.message), 'danger');
		case 'tool_returned':
			return l(ev.is_error ? `${ev.tool} failed` : `${ev.tool} done`, undefined, ev.is_error ? 'danger' : undefined);
		case 'decision':
			return ev.decision === 'allow'
				? l('Allowed automatically', court(ev.why), 'ok')
				: ev.decision === 'ask'
					? l('Asked for your approval', court(ev.why), 'attention')
					: l('Denied', court(ev.why), 'danger');
		case 'resolved':
			return ev.state?.status === 'allowed'
				? l(`You allowed it${ev.decision === 'for_hub' ? ' in this hub' : ev.decision === 'for_task' ? ' for this reply' : ev.decision === 'always' ? ', always' : ''}`, undefined, 'ok')
				: l('You denied it', undefined, 'danger');
		case 'question_answered':
			return l('You answered its question');
		case 'task_completed':
			return l(`${qui} replied`, court(ev.summary), 'ok');
		case 'task_failed':
			return l(`${qui} failed`, court(ev.reason ?? ev.error), 'danger');
		case 'task_cancelled':
			return l(`${qui} stopped it`);
		case 'task_suspended':
			return l(ev.reason === 'budget' ? 'Paused at its limit for one reply' : 'Paused', ev.dimension);
		case 'task_continued':
			return l('You let it continue');
		case 'task_resumed':
			return l('Resumed');
		case 'undo':
			return l('Its changes were undone');
		case 'label_removed':
			return l('You lifted a label', court(ev.reason));
		case 'thread_redirected':
			return l(`${qui} passed your message to Hubio`);
		case 'hub_created':
			return l(`${qui} created a hub`, ev.name);
		default:
			return l(`${qui}: ${String(ev.type).replaceAll('_', ' ')}`);
	}
}

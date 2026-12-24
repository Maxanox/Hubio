// Protocole d'événements des agents Hubio, côté interface : le pendant TypeScript de la
// crate `hubio-agent-events` (inspirée d'AG-UI). Le cœur traduit le journal d'une
// tâche en fil d'événements (méthode `task_stream`) ; ce module en donne les
// types et le replie en une vue prête à afficher (`applyEvent`).
//
// Reprendre un fil : repasser `thread.last` en `after`. Si `applyEvent`
// lève une erreur, un événement a été manqué : repartir de `newThread()`.

import type { Budget, Dimension, Resolution, SuspendReason, TaskState } from './core.js';

/** Version du protocole d'événements (même valeur que `PROTOCOL_VERSION`). */
export const PROTOCOL_VERSION = '0.1.0';

export interface Labels {
	private?: boolean;
	untrusted?: boolean;
}

export type Role = 'user' | 'assistant' | 'reasoning';
export type ToolStatus = 'done' | 'error' | 'denied' | 'indeterminate';
export type RunOutcome = 'done' | 'cancelled';

/** L'état d'une tâche suivi par le fil. */
export interface TaskView {
	status: TaskState;
	suspended?: SuspendReason;
	exhausted?: Dimension;
	goal: string;
	agent?: string;
	limits: Budget;
	actions_used: number;
	tools?: string[];
	pending: number[];
	labels: Labels;
	/** La liste de tâches publiée par l'agent (outil todo_write). */
	todo?: TodoItem[];
	/** Les questions posées à l'utilisateur (outil ask_user) et leurs réponses. */
	questions?: Question[];
}

export interface QuestionOption {
	label: string;
	detail?: string;
}
export interface Question {
	request: number;
	op: string;
	question: string;
	options: QuestionOption[];
	/** Le choix conseillé par l'agent (rang dans options). */
	recommended?: number;
	/** Le choix de l'utilisateur, une fois fait. */
	choice?: number;
}

export type TodoStatus = 'pending' | 'in_progress' | 'done';
export interface TodoItem {
	title: string;
	status: TodoStatus;
}

/** One of an agent's task lists: a conversation can hold several, and a later
 *  reply can pick one up again (#lib/todo-lists.ts). */
export interface TodoList {
	id: string;
	title?: string;
	items: TodoItem[];
	/** The journal event that last wrote it. */
	updated: number;
}

export type PatchOp =
	| { op: 'add'; path: string; value: unknown }
	| { op: 'remove'; path: string }
	| { op: 'replace'; path: string; value: unknown };

/** Ce qui s'est passé : le champ `type` distingue les cas. */
export type EventKind =
	// Cycle de vie
	| { type: 'run_started'; goal: string; agent?: string; limits: Budget }
	| { type: 'run_suspended'; reason: SuspendReason; dimension?: Dimension }
	| { type: 'run_resumed' }
	| { type: 'run_finished'; outcome: RunOutcome; summary?: string }
	| { type: 'run_error'; message: string }
	| { type: 'step_started'; step: string }
	| { type: 'step_finished'; step: string }
	// Messages
	| { type: 'text_message_start'; message_id: string; role: Role }
	| { type: 'text_message_content'; message_id: string; delta: string }
	| { type: 'text_message_end'; message_id: string }
	// Appels d'outils
	| { type: 'tool_call_start'; call_id: string; tool: string; parent_message_id?: string }
	| { type: 'tool_call_args'; call_id: string; delta: string }
	| { type: 'tool_call_end'; call_id: string }
	| { type: 'tool_call_running'; call_id: string }
	| {
			type: 'tool_call_result';
			call_id: string;
			status: ToolStatus;
			content: string;
			truncated?: boolean;
			labels: Labels;
			undoable?: boolean;
	  }
	// Approbations
	| {
			type: 'approval_requested';
			request: number;
			component: string;
			capabilities: string[];
			reason: string;
			call_id?: string;
	  }
	| { type: 'approval_resolved'; request: number; approved: boolean; resolution?: Resolution; reason: string }
	| { type: 'action_denied'; request: number; capability: string; reason: string; call_id?: string }
	| { type: 'action_reported'; request: number; outcome: 'done' | 'failed'; detail: string }
	// État
	| { type: 'state_snapshot'; snapshot: TaskView }
	| { type: 'state_delta'; delta: PatchOp[] }
	// Extension
	| { type: 'custom'; name: string; value: unknown }
	| { type: 'raw'; kind: string; body: unknown };

/** Un événement du fil : `seq` est le numéro de l'événement du journal source. */
export type HubioEvent = { seq: number; ts_ms: number; task: number } & EventKind;

/** Réponse de `task_stream`. */
export interface StreamPage {
	events: HubioEvent[];
	last: number;
}

export interface Message {
	id: string;
	role: Role;
	text: string;
	done: boolean;
}

export interface ToolCall {
	id: string;
	tool: string;
	arguments: string;
	running: boolean;
	status?: ToolStatus;
	result?: string;
	labels: Labels;
	undoable: boolean;
}

export interface Approval {
	request: number;
	component: string;
	capabilities: string[];
	reason: string;
	call_id?: string;
	approved?: boolean;
	resolution?: Resolution;
}

export type Item =
	| { item: 'message'; id: string }
	| { item: 'tool_call'; id: string }
	| { item: 'approval'; request: number }
	| { item: 'todo'; items: TodoItem[] }
	| { item: 'question'; request: number }
	| { item: 'event'; event: HubioEvent };

/** Le fil replié. */
export interface Thread {
	last: number;
	state?: TaskView;
	items: Item[];
	messages: Record<string, Message>;
	toolCalls: Record<string, ToolCall>;
	approvals: Record<number, Approval>;
	/** Quand l'activité en cours a commencé (heure du cœur, ms) : le chrono
	 *  de la conversation part de là, pas du moment où la page s'affiche. */
	since?: number;
	/** Le dernier modèle qui a répondu dans ce fil. */
	model?: { model: string; location?: string };
	/** Pourquoi la tâche a échoué (l'agent a renoncé). */
	error?: string;
}

export function newThread(): Thread {
	return { last: 0, items: [], messages: {}, toolCalls: {}, approvals: {} };
}

function tokens(path: string): string[] {
	if (path === '') return [];
	if (!path.startsWith('/')) throw new Error(`invalid path: ${path}`);
	return path
		.slice(1)
		.split('/')
		.map((t) => t.replaceAll('~1', '/').replaceAll('~0', '~'));
}

/** Applique un JSON Patch (add, remove, replace) et rend le nouveau document. */
export function applyPatch<T>(doc: T, ops: PatchOp[]): T {
	// Copie en JSON plutôt que structuredClone, plus sûr sous Servo.
	let root: unknown = JSON.parse(JSON.stringify(doc));
	for (const op of ops) {
		const path = tokens(op.path);
		const last = path.pop();
		if (last === undefined) {
			root = op.op === 'remove' ? null : op.value;
			continue;
		}
		let parent = root as Record<string, unknown> | unknown[];
		for (const t of path) {
			const next = Array.isArray(parent) ? parent[Number(t)] : parent?.[t];
			if (next === undefined || next === null) throw new Error(`path not found: ${op.op} ${op.path}`);
			parent = next as Record<string, unknown> | unknown[];
		}
		if (Array.isArray(parent)) {
			const i = last === '-' ? parent.length : Number(last);
			if (op.op === 'add') parent.splice(i, 0, op.value);
			else if (op.op === 'remove') parent.splice(i, 1);
			else parent[i] = op.value;
		} else {
			if (op.op !== 'add' && !(last in parent)) throw new Error(`path not found: ${op.path}`);
			if (op.op === 'remove') delete parent[last];
			else parent[last] = op.value;
		}
	}
	return root as T;
}

/**
 * La liste de tâches a changé. Tant que l'utilisateur n'a rien écrit depuis
 * la dernière carte, elle est mise à jour sur place ; sinon une carte neuve
 * est posée en bas du fil, et l'ancienne reste comme elle était.
 */
function setTodo(thread: Thread) {
	const items = thread.state?.todo ?? [];
	for (let i = thread.items.length - 1; i >= 0; i--) {
		const it = thread.items[i];
		if (it.item === 'todo') {
			it.items = items;
			return;
		}
		if (it.item === 'message' && thread.messages[it.id]?.role === 'user') break;
	}
	if (items.length > 0) thread.items.push({ item: 'todo', items });
}

/** Replie un événement dans le fil (modifie `thread` et le rend). */
export function applyEvent(thread: Thread, e: HubioEvent): Thread {
	thread.last = Math.max(thread.last, e.seq);
	// Tout sauf la suite d'un texte ou d'arguments en cours marque un changement d'activité.
	if (!['text_message_content', 'tool_call_args', 'state_snapshot', 'state_delta'].includes(e.type))
		thread.since = e.ts_ms;
	if (e.type === 'custom' && e.name === 'model_used') {
		thread.model = e.value as Thread['model'];
		return thread;
	}
	if (e.type === 'run_error') thread.error = e.message;
	switch (e.type) {
		case 'state_snapshot':
			thread.state = e.snapshot;
			break;
		case 'state_delta':
			if (!thread.state) throw new Error('delta received before the state');
			thread.state = applyPatch(thread.state, e.delta);
			if (e.delta.some((op) => op.path === '/todo' || op.path.startsWith('/todo/'))) setTodo(thread);
			// Une question nouvelle prend place dans le fil ; sa réponse s'y lit ensuite.
			for (const q of thread.state.questions ?? []) {
				if (!thread.items.some((it) => it.item === 'question' && it.request === q.request))
					thread.items.push({ item: 'question', request: q.request });
			}
			break;
		case 'text_message_start':
			thread.items.push({ item: 'message', id: e.message_id });
			thread.messages[e.message_id] = { id: e.message_id, role: e.role, text: '', done: false };
			break;
		case 'text_message_content': {
			const m = thread.messages[e.message_id];
			if (m) m.text += e.delta;
			break;
		}
		case 'text_message_end': {
			const m = thread.messages[e.message_id];
			if (m) m.done = true;
			break;
		}
		case 'tool_call_start':
			if (!thread.toolCalls[e.call_id]) thread.items.push({ item: 'tool_call', id: e.call_id });
			thread.toolCalls[e.call_id] = {
				id: e.call_id,
				tool: e.tool,
				arguments: '',
				running: false,
				labels: {},
				undoable: false
			};
			break;
		case 'tool_call_args': {
			const c = thread.toolCalls[e.call_id];
			if (c) c.arguments += e.delta;
			break;
		}
		case 'tool_call_end':
			break;
		case 'tool_call_running': {
			const c = thread.toolCalls[e.call_id];
			if (c) c.running = true;
			break;
		}
		case 'tool_call_result': {
			const c = thread.toolCalls[e.call_id];
			if (c) {
				c.running = false;
				c.status = e.status;
				c.result = e.content;
				c.labels = e.labels;
				c.undoable = e.undoable ?? false;
			}
			break;
		}
		case 'approval_requested':
			thread.items.push({ item: 'approval', request: e.request });
			thread.approvals[e.request] = {
				request: e.request,
				component: e.component,
				capabilities: e.capabilities,
				reason: e.reason,
				call_id: e.call_id
			};
			break;
		case 'approval_resolved': {
			const a = thread.approvals[e.request];
			if (a) {
				a.approved = e.approved;
				a.resolution = e.resolution;
			}
			break;
		}
		default:
			thread.items.push({ item: 'event', event: e });
	}
	return thread;
}

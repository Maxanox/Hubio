// Client du cœur Hubio. Toute communication passe par des requêtes
// hubio://core/<méthode>?params=<JSON>, que le shell intercepte et confie au
// cœur. Les types suivent wit/hubio.wit (interface « user »).

export type TaskState = 'running' | 'cancelled' | 'done';

export interface Task {
	id: number;
	description: string;
	budget: number;
	used: number;
	state: TaskState;
	agent?: string;
}

export interface PendingRequest {
	request: number;
	task: number;
	component: string;
	capability: string;
	reason: string;
}

export type RequestState =
	| { status: 'allowed'; request: number; reason: string }
	| { status: 'pending'; request: number; reason: string }
	| { status: 'denied'; request: number; reason: string };

export interface Component {
	id: string;
	name: string;
	version: string;
	kind: 'app' | 'agent' | 'service';
	entry: string;
	capabilities: string[];
	provides: string[];
}

export interface AuditEntry {
	seq: number;
	ts_ms: number;
	actor: string;
	event: { type: string; [key: string]: unknown };
	prev: string;
	hash: string;
}

export class CoreError extends Error {}

async function call<T>(method: string, params?: unknown): Promise<T> {
	const query = params === undefined ? '' : '?params=' + encodeURIComponent(JSON.stringify(params));
	const response = await fetch('hubio://core/' + method + query);
	const body = await response.json();
	if (!body.ok) throw new CoreError(body.error ?? 'erreur inconnue');
	return body.result as T;
}

export const core = {
	ping: () => call<{ pong: boolean; version: string }>('ping'),
	listComponents: () => call<Component[]>('list_components'),
	createTask: (description: string, budget: number, agent?: string) =>
		call<Task>('create_task', agent ? { description, budget, agent } : { description, budget }),
	cancelTask: (task: number) => call<Task>('cancel_task', { task }),
	listTasks: () => call<Task[]>('list_tasks'),
	listPending: () => call<PendingRequest[]>('list_pending'),
	resolve: (request: number, approve: boolean) =>
		call<RequestState>('resolve', { request, approve }),
	auditTail: (limit: number) => call<AuditEntry[]>('audit_tail', { limit })
};

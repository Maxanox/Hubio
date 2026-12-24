<script lang="ts">
	// Settings › Connected agents (docs/connected-agents.md): agents that run
	// elsewhere (Claude Code, Claude Desktop…) and drive Hubio over MCP. Each
	// has a name, an access level and a token, shown once. The core decides
	// what they may do; Settings › Safety applies to them like to any agent.
	import { onMount } from 'svelte';
	import { core, type Connection, type ConnectionAccess, type Connections } from '#lib';
	import { session } from '#lib/session.svelte.js';
	import { snippets } from './connect.js';

	let view = $state<Connections | null>(null);
	let error = $state('');
	let busy = $state(false);

	let adding = $state(false);
	let name = $state('Claude');
	let access: ConnectionAccess = $state('full');

	/** The token just made, and the agent it is for. */
	let secret = $state<{ connection: Connection; token: string } | null>(null);
	let chosen = $state('code');
	let copied = $state<'' | 'copied' | 'selected'>('');
	let field: HTMLTextAreaElement | undefined = $state();
	/** The agent whose removal, or new token, was clicked once. */
	let confirming = $state<{ id: string; what: 'remove' | 'token' } | null>(null);

	const ACCESS: [ConnectionAccess, string, string][] = [
		['full', 'Full control', 'It can also change things, with the same approvals as Hubio.'],
		['read', 'Read only', 'It searches, opens and reads. It changes nothing.']
	];

	onMount(() => {
		void refresh();
		// The service says hello every 30 s, and agents come and go.
		const timer = setInterval(refresh, 5000);
		return () => clearInterval(timer);
	});

	const plain = (e: unknown) => String(e).replace(/^Error: /, '');

	async function refresh() {
		try {
			view = await core.connections();
		} catch (e) {
			error = plain(e);
		}
	}

	async function run<T>(action: () => Promise<T>): Promise<T | undefined> {
		if (busy) return;
		busy = true;
		error = '';
		try {
			return await action();
		} catch (e) {
			error = plain(e);
		} finally {
			busy = false;
			await refresh();
			void session.refresh();
		}
	}

	function reveal(made?: { connection: Connection; token?: string | null }) {
		confirming = null;
		if (!made?.token) return;
		secret = { connection: made.connection, token: made.token };
		copied = '';
		adding = false;
	}
	const add = async () => reveal(await run(() => core.createConnection(name.trim(), access)));
	const newToken = async (id: string) => reveal(await run(() => core.updateConnection(id, { new_token: true })));
	async function remove(id: string) {
		await run(() => core.deleteConnection(id));
		confirming = null;
		if (secret?.connection.id === id) secret = null;
	}

	const service = $derived(view?.service);
	const ways = $derived(secret && service ? snippets(service, secret.token) : []);
	const way = $derived(ways.find((w) => w.id === chosen) ?? ways[0]);

	/** Servo has no clipboard for pages yet: where copying fails, the text is
	 *  left selected for Ctrl+C. */
	async function copy() {
		if (!field || !way) return;
		field.focus();
		field.select();
		let done = false;
		try {
			await navigator.clipboard.writeText(way.text);
			done = true;
		} catch {
			try {
				done = document.execCommand('copy');
			} catch {
				done = false;
			}
		}
		copied = done ? 'copied' : 'selected';
	}

	function ago(ms?: number | null): string {
		if (!ms) return 'never used';
		const minutes = Math.floor((Date.now() - ms) / 60_000);
		if (minutes < 2) return 'used just now';
		if (minutes < 60) return `used ${minutes} min ago`;
		if (minutes < 48 * 60) return `used ${Math.floor(minutes / 60)} h ago`;
		return `used ${Math.floor(minutes / 1440)} days ago`;
	}
</script>

{#if view && !view.service.running}
	<p class="hb-hint error">
		The service that agents connect to (hubio-mcpd) isn't running, so none can reach Hubio right now.
	</p>
{/if}

{#if secret && way}
	<section class="secret">
		<h2 class="hb-label">Connect {secret.connection.name}</h2>
		<p class="hb-hint">
			This holds its secret token, shown only now. Whoever has it can use this connection: keep it to
			yourself.
		</p>
		<div class="choices">
			{#each ways as w (w.id)}
				<button
					type="button"
					class={['hb-chip', w.id === way.id && 'taken']}
					aria-pressed={w.id === way.id}
					onclick={() => {
						chosen = w.id;
						copied = '';
					}}>{w.label}</button
				>
			{/each}
		</div>
		<p class="hb-hint">{way.where}</p>
		<textarea
			bind:this={field}
			class="hb-input code"
			readonly
			spellcheck="false"
			rows={way.id === 'desktop' ? 16 : 4}
			value={way.text}
			aria-label="What to paste"
		></textarea>
		<div class="choices">
			<button class="hb-btn primary" onclick={copy}>Copy</button>
			<button class="hb-btn quiet" onclick={() => (secret = null)}>Done</button>
			{#if copied}
				<span class="hb-hint" role="status">{copied === 'copied' ? 'Copied' : 'Selected: press Ctrl+C'}</span>
			{/if}
		</div>
	</section>
{:else if secret}
	<p class="hb-hint error">
		The connection is made, but there is nothing to connect to until hubio-mcpd runs. Its token:
		<code>{secret.token}</code>
	</p>
{/if}

{#if view}
	{#if view.connections.length}
		<section class="flex flex-col gap-3">
			<h2 class="hb-label">Your agents</h2>
			{#each view.connections as c (c.id)}
				<div class="agent">
					<div class="top">
						<span class="min-w-0 flex-1">
							<span class="name">{c.name}</span>
							<span class="hb-hint block">
								{#if !c.enabled}off · {/if}{c.working ? 'working now' : ago(c.last_used_ms)}{c.client ? ` · ${c.client}` : ''}
							</span>
						</span>
						<button
							class="hb-btn quiet"
							disabled={busy}
							onclick={() => run(() => core.setComponentEnabled(c.id, !c.enabled))}
							>{c.enabled ? 'Turn off' : 'Turn on'}</button
						>
					</div>
					<div class="choices">
						{#each ACCESS as [id, label] (id)}
							<button
								type="button"
								class={['hb-chip', c.access === id && 'taken']}
								aria-pressed={c.access === id}
								disabled={busy}
								onclick={() => c.access !== id && run(() => core.updateConnection(c.id, { access: id }))}
								>{label}</button
							>
						{/each}
						<span class="flex-1"></span>
						{#if confirming?.id === c.id}
							<span class="hb-hint">
								{confirming.what === 'remove'
									? 'It loses its access at once, and what it is doing stops.'
									: 'The one it has stops working at once.'}
							</span>
							<button
								class="hb-btn danger"
								disabled={busy}
								onclick={() => (confirming?.what === 'remove' ? remove(c.id) : newToken(c.id))}
								>{confirming.what === 'remove' ? 'Remove' : 'Make a new token'}</button
							>
							<button class="hb-btn quiet" onclick={() => (confirming = null)}>Cancel</button>
						{:else}
							<button class="hb-btn quiet" onclick={() => (confirming = { id: c.id, what: 'token' })}
								>New token…</button
							>
							<button class="hb-btn quiet" onclick={() => (confirming = { id: c.id, what: 'remove' })}
								>Remove…</button
							>
						{/if}
					</div>
				</div>
			{/each}
		</section>
	{/if}

	{#if adding || !view.connections.length}
		<form
			class="flex flex-col gap-3"
			onsubmit={(e) => {
				e.preventDefault();
				void add();
			}}
		>
			<h2 class="hb-label">Add an agent</h2>
			<input class="hb-input" bind:value={name} maxlength="40" aria-label="Name" placeholder="Name" />
			<div class="choices">
				{#each ACCESS as [id, label] (id)}
					<button
						type="button"
						class={['hb-chip', access === id && 'taken']}
						aria-pressed={access === id}
						onclick={() => (access = id)}>{label}</button
					>
				{/each}
			</div>
			<p class="hb-hint">
				{ACCESS.find(([id]) => id === access)?.[2]} Hidden folders, like the one with your SSH keys, and
				Hubio's memory stay out of its reach.
			</p>
			<div class="choices">
				<button class="hb-btn primary" type="submit" disabled={busy || !name.trim()}>Add</button>
				{#if view.connections.length}
					<button class="hb-btn quiet" type="button" onclick={() => (adding = false)}>Cancel</button>
				{/if}
			</div>
		</form>
	{:else}
		<div><button class="hb-btn" onclick={() => (adding = true)}>Add an agent…</button></div>
	{/if}
{/if}
{#if error}<p class="hb-hint error">{error}</p>{/if}

<style>
	.secret,
	.agent {
		display: flex;
		flex-direction: column;
		gap: 0.75rem;
		padding: 0.875rem;
		border: 1px solid var(--hb-line);
		border-radius: var(--hb-radius-sm);
	}
	.secret {
		border-color: var(--hb-line-strong);
		background: var(--hb-surface);
	}
	.top {
		display: flex;
		align-items: center;
		gap: 0.75rem;
	}
	.name {
		font-weight: 500;
		color: var(--hb-text);
	}
	.code {
		width: 100%;
		font-family: ui-monospace, monospace;
		font-size: var(--hb-text-xs, 0.75rem);
		line-height: 1.5;
		resize: none;
		word-break: break-all;
	}
	.choices {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0.375rem;
	}
	.choices .hb-chip {
		cursor: pointer;
	}
	.choices .taken {
		background: var(--hb-surface-hover);
		border-color: var(--hb-line-strong);
		color: var(--hb-text);
	}
	.error {
		color: var(--hb-danger);
	}
</style>

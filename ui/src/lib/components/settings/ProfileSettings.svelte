<script lang="ts">
	// Settings › Profile: the typed fields about the user (docs/profil.md),
	// each empty until filled here or by Hubio. The core holds the list, checks
	// the formats and keeps the values (crates/hubio-core/src/profile.rs). A
	// field saves when you leave it or press Enter.
	import { onMount } from 'svelte';
	import { core, type Profile, type ProfileAccess, type ProfileField } from '#lib';
	import WebFormSettings from './WebFormSettings.svelte';

	let profile = $state<Profile | null>(null);
	/** What is being typed, by field; gone once saved. */
	let drafts = $state<Record<string, string>>({});
	/** The error of a field, under it. */
	let errors = $state<Record<string, string>>({});
	let error = $state('');
	let clearing = $state(false);
	/** `error` is that of the last read: it goes with the next one that works. */
	let unread = false;
	/** The value being saved, by field: Enter, then leaving, saves once. */
	const saving: Record<string, string> = {};

	const GROUPS: [string, string[]][] = [
		['You', ['first_name', 'last_name', 'nickname', 'pronouns', 'birth_date']],
		['Contact', ['email', 'phone']],
		['Address', ['street', 'postal_code', 'city', 'country']],
		['Everyday life', ['language', 'occupation', 'organization']]
	];
	const ACCESS: [ProfileAccess, string][] = [
		['always', 'Hubio knows it'],
		['when_needed', 'Hubio: when needed'],
		['never', 'Hidden from Hubio']
	];
	const LANGUAGES = 'ar bn cs da de el en en-GB en-US es fi fr he hi hu id it ja ko nl no pl pt pt-BR ro ru sv th tr uk ur vi zh-Hans zh-Hant'.split(' ');

	const groups = $derived.by(() => {
		if (!profile) return [];
		const placed = new Set(GROUPS.flatMap(([, ids]) => ids));
		const all = GROUPS.map(([title, ids]) => ({
			title,
			fields: ids.flatMap((id) => profile!.fields.find((f) => f.id === id) ?? [])
		}));
		// A field added to the core later still shows.
		const others = profile.fields.filter((f) => !placed.has(f.id));
		return others.length ? [...all, { title: 'Other', fields: others }] : all;
	});

	function namer(type: 'region' | 'language'): (code: string) => string {
		try {
			const names = new Intl.DisplayNames(['en'], { type });
			return (code) => names.of(code) ?? code;
		} catch {
			return (code) => code;
		}
	}
	const country = namer('region');
	const language = namer('language');
	/** The choices of a field that has a closed list, sorted by name. */
	function choices(f: ProfileField): [string, string][] {
		const codes = f.format === 'country' ? profile!.countries : LANGUAGES;
		const all = f.value && !codes.includes(f.value) ? [...codes, f.value] : codes;
		const name = f.format === 'country' ? country : language;
		return all.map((c): [string, string] => [c, name(c)]).sort((a, b) => a[1].localeCompare(b[1], 'en'));
	}

	const said = (e: unknown) => String(e).replace(/^Error: /, '');

	async function read() {
		try {
			profile = await core.getProfile();
			if (unread) error = '';
			unread = false;
		} catch (e) {
			error = said(e);
			unread = true;
		}
	}
	onMount(() => {
		read();
		// Hubio may fill a field while the page is open.
		const timer = setInterval(read, 3000);
		return () => clearInterval(timer);
	});

	async function save(f: ProfileField, value: string) {
		if (value.trim() === (f.value ?? '')) {
			delete drafts[f.id];
			delete errors[f.id];
			return;
		}
		if (saving[f.id] === value) return;
		saving[f.id] = value;
		try {
			profile = await core.setProfileField(f.id, value);
			delete errors[f.id];
			// Unless something else was typed meanwhile.
			if (drafts[f.id] === undefined || drafts[f.id] === value) delete drafts[f.id];
		} catch (e) {
			errors[f.id] = said(e);
		} finally {
			delete saving[f.id];
		}
	}

	async function change(action: () => Promise<Profile>): Promise<boolean> {
		error = '';
		try {
			profile = await action();
			return true;
		} catch (e) {
			error = said(e);
			unread = false;
			return false;
		}
	}

	async function clear() {
		if (!(await change(core.clearProfile))) return;
		drafts = {};
		errors = {};
		clearing = false;
	}

	const filled = $derived(profile?.fields.some((f) => f.value !== null || f.former) ?? false);
	const limited = $derived(!!profile && (!profile.memory_enabled || profile.recall === 'off'));
</script>

<header>
	<h1 class="hb-title">Profile</h1>
	<p class="hb-text">
		What Hubio and your apps can use about you: your name on the Home, your address in a letter. Everything is
		optional and kept on this computer. Fill it here, or just tell Hubio.
	</p>
</header>

{#if profile?.unavailable}
	<p class="hb-text">The profile is unavailable: its database could not be opened ({profile.unavailable}).</p>
{:else if profile}
	{#if limited}
		<p class="hb-hint">
			{#if !profile.memory_enabled}
				Hubio's memory is off (Memory): it neither reads nor fills these fields. The Home and your apps still do.
			{:else}
				Hubio recalls nothing by itself (Memory): it reads a field only when a request needs it.
			{/if}
		</p>
	{/if}
	{#each groups as g (g.title)}
		<section class="flex flex-col">
			<h2 class="hb-label">{g.title}</h2>
			{#each g.fields as f (f.id)}
				<div class="field">
					<label class="name" for="profile-{f.id}">{f.label}</label>
					<div class="value">
						{#if f.format === 'country' || f.format === 'language'}
							<select id="profile-{f.id}" class="hb-input" value={f.value ?? ''} onchange={(e) => save(f, e.currentTarget.value)}>
								<option value="">Not set</option>
								{#each choices(f) as [code, name] (code)}<option value={code}>{name}</option>{/each}
							</select>
						{:else}
							<input
								id="profile-{f.id}"
								class="hb-input"
								placeholder={f.help}
								maxlength="200"
								autocomplete="off"
								value={drafts[f.id] ?? f.value ?? ''}
								oninput={(e) => (drafts[f.id] = e.currentTarget.value)}
								onblur={(e) => drafts[f.id] !== undefined && save(f, e.currentTarget.value)}
								onkeydown={(e) => e.key === 'Enter' && save(f, e.currentTarget.value)}
							/>
						{/if}
						{#if errors[f.id]}<p class="hb-hint error">{errors[f.id]}</p>{/if}
						{#if f.value !== null && f.origin !== 'user'}
							<p class="hb-hint">
								Filled by {f.origin === 'outside' || f.origin === 'connected' ? 'a connected agent' : 'Hubio'}{f.private ? ' from a private request' : ''} ·
								<button
									type="button"
									class="link"
									title={f.former ? 'The value becomes yours, and the one before it is erased' : 'The value becomes yours'}
									onclick={() => change(() => core.setProfileField(f.id, f.value ?? ''))}>Keep</button
								>
							</p>
						{:else if f.value === null && f.former}
							<p class="hb-hint">
								Emptied: the value can still come back with Undo ·
								<button type="button" class="link" onclick={() => change(() => core.setProfileField(f.id, ''))}>Erase it for good</button>
							</p>
						{/if}
						{#if f.apps.length}<p class="hb-hint">Read by {f.apps.join(', ')}</p>{/if}
					</div>
					<select
						class="hb-input access"
						aria-label="What Hubio gets of {f.label}"
						value={f.access}
						onchange={(e) => {
							const access = e.currentTarget.value as ProfileAccess;
							change(() => core.setProfileAccess(f.id, access));
						}}
					>
						{#each ACCESS as [id, title] (id)}<option value={id}>{title}</option>{/each}
					</select>
				</div>
			{/each}
		</section>
	{/each}
	<p class="hb-hint">
		“Hubio knows it” gives the value to Hubio at the start of each request, and so to the model you chose, in the cloud
		or on this computer. “When needed” gives it only when a request calls for it. An app reads a field only if you
		approved that right.
	</p>
	<WebFormSettings fields={profile.fields} />
	{#if filled}
		<div class="flex gap-2">
			{#if clearing}
				<button type="button" class="hb-btn danger" onclick={clear}>Empty every field</button>
				<button type="button" class="hb-btn quiet" onclick={() => (clearing = false)}>Keep</button>
			{:else}
				<button type="button" class="hb-btn quiet" onclick={() => (clearing = true)}>Empty the profile…</button>
			{/if}
		</div>
	{/if}
{/if}
{#if error}<p class="hb-hint error">{error}</p>{/if}

<style>
	header {
		display: flex;
		flex-direction: column;
		gap: 0.25rem;
	}
	.field {
		display: flex;
		align-items: flex-start;
		gap: 0.75rem;
		padding: 0.5rem 0;
	}
	.name {
		flex: none;
		width: 9rem;
		padding-top: 0.4375rem;
		font-size: var(--hb-text-sm);
		color: var(--hb-text-2);
	}
	.value {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 0.25rem;
	}
	.value .hb-input {
		width: 100%;
	}
	.access {
		flex: none;
		width: 11.5rem;
		color: var(--hb-text-2);
	}
	.link {
		color: var(--hb-text);
		text-decoration: underline;
		cursor: pointer;
	}
	.error {
		color: var(--hb-danger);
	}
</style>

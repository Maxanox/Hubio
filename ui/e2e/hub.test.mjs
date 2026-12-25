// A hub made by an agent (its app, its doc, its widget), as the user meets
// it. Run after "npm run build": npm test.
import assert from 'node:assert/strict';
import { after, before, test } from 'node:test';
import { launch, open, serve } from './fake.mjs';

const APP = 'user.wed-lisbonne';
const DOC = '~/Documents/Docs/Lisbonne.md';
const FULL = [
	{ kind: 'member', member: { kind: 'app', target: APP }, size: 'large' },
	{ kind: 'member', member: { kind: 'doc', target: DOC }, size: 'tall' },
	{ kind: 'resources', size: 'small' },
	{ kind: 'threads', size: 'small' }
];

function machine({ approved = false, card = null, blocks = FULL, widgets = {} } = {}) {
	const now = Date.now();
	const member = (kind, target) => ({ kind, target, added_ms: now, added_by: 'connected.claude' });
	return {
		core: {
			// The app came after the interface read the components.
			list_components: [],
			list_apps: [
				{
					id: APP, name: 'WED Lisbonne', version: '0.1.0', origin: 'user', generated: true, description: 'The trip.',
					rights: [{ capability: 'storage:kv:readwrite', label: 'keep its own data', granted: approved }],
					approved
				}
			],
			list_tasks: [], list_pending: [], list_hubs: [], audit_tail: [],
			web_pages: { open: [], kept: [] }
		},
		hubs: {
			lisbonne: {
				id: 'lisbonne', name: 'WED Lisbonne', description: '', archived: false, created_ms: now, updated_ms: now,
				created_by: 'connected.claude', grants: [], tasks: [],
				members: [member('app', APP), member('file', '~/Documents/budget.csv')],
				docs: [{ path: DOC, added_ms: now, added_by: 'connected.claude' }],
				blocks,
				previews: { [APP]: { label: 'Countdown', card, updated_ms: card ? now : null, approved } },
				widgets
			}
		},
		files: {
			[DOC]: {
				target: DOC, exists: true, dir: false, size: 9000, modified_ms: now, truncated: true,
				text: '# Lisbonne\n\n' + Array.from({ length: 60 }, (_, i) => `- Step ${i + 1} of the trip, with its address`).join('\n')
			}
		}
	};
}

let server, browser;
before(async () => {
	server = await serve();
	browser = await launch();
});
after(async () => {
	await browser?.close();
	server?.close();
});
const show = (state, route = '/hub?id=lisbonne') => open(browser, server.url, route, state);
const launched = (page) => page.evaluate(() => window.calls.filter((c) => c.startsWith('launch')));

test('an app that waits for approval shows its rights, then opens in the hub', async () => {
	const page = await show(machine());
	// Its name, not its identifier.
	await page.locator('.block-item .title', { hasText: 'WED Lisbonne' }).click();
	const rights = page.getByRole('complementary', { name: 'Rights of WED Lisbonne' });
	await rights.getByText('storage:kv:readwrite').waitFor();
	assert.deepEqual(await launched(page), []);
	// Closed: still in the hub, nothing opened.
	await rights.getByRole('button', { name: 'Close' }).click();
	await rights.waitFor({ state: 'detached' });
	assert.deepEqual(await launched(page), []);

	// The empty widget says what to do.
	await page.getByRole('button', { name: 'Approve and open', exact: true }).click();
	await rights.getByRole('button', { name: 'Approve and open' }).click();
	await page.waitForFunction(() => window.calls.some((c) => c.startsWith('launch')));
	const calls = await page.evaluate(() => window.calls);
	assert.ok(calls.indexOf(`approve_app ${APP}`) < calls.indexOf(`launch ${APP}`), calls.join(', '));
	assert.deepEqual(await launched(page), [`launch ${APP}`]);
	assert.match(page.url(), /#\/hub\?id=lisbonne/);
	await page.close();
});

test('an approved app opens at once; its empty widget offers to open it', async () => {
	const page = await show(machine({ approved: true }));
	await page.locator('.block-item').getByRole('button', { name: 'Open', exact: true }).last().click();
	await page.waitForFunction(() => window.calls.some((c) => c.startsWith('launch')));
	assert.equal(await page.getByRole('complementary', { name: /Rights of/ }).count(), 0);
	await page.close();
});

test('the page of an app shows its rights too', async () => {
	const page = await show(machine(), `/app?id=${APP}&item=day-2`);
	const rights = page.getByRole('complementary', { name: 'Rights of WED Lisbonne' });
	await rights.waitFor();
	assert.deepEqual(await launched(page), []);
	await rights.getByRole('button', { name: 'Approve and open' }).click();
	await page.waitForFunction(() => window.calls.some((c) => c.startsWith('launch')));
	await page.close();
});

test("a long doc does not stretch the blocks beside it", async () => {
	const page = await show(machine());
	await page.locator('.doc-md').getByText('Step 60 ').waitFor({ state: 'attached' });
	const heights = () => page.locator('.block-item').evaluateAll((all) => all.map((b) => Math.round(b.getBoundingClientRect().height)));
	const [large, tall, small, threads] = await heights();
	assert.equal(large, tall);
	assert.equal(small, threads);
	// Two rows and the gap between them, not the length of the doc.
	assert.equal(tall, 2 * small + 16);
	assert.ok(tall < 600, `${tall}px`);
	// Cut inside its block, with the fade that says so.
	await page.locator('.shown.doc.cut').waitFor();
	await page.close();
});

test('a widget without an app shows in the hub', async () => {
	const blocks = [{ kind: 'widget', widget: 'w1', size: 'wide' }];
	const widgets = { w1: { name: 'Lisbon countdown', card: { value: '12 days' }, updated_ms: Date.now() } };
	const page = await show(machine({ blocks, widgets }));
	await page.getByText('12 days').waitFor();
	await page.locator('.block-item .header', { hasText: 'Lisbon countdown' }).waitFor();
	await page.close();
});

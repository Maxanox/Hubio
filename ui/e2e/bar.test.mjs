// The right of the top bar: quiet at rest, its menu, what comes when there
// is something to say. Run after "npm run build": npm test.
import assert from 'node:assert/strict';
import { after, before, test } from 'node:test';
import { launch, open, serve } from './fake.mjs';

let server, browser;
before(async () => {
	server = await serve();
	browser = await launch();
});
after(async () => {
	await browser?.close();
	server?.close();
});

const wifi = { kind: 'wifi', interface: 'wlan0' };
const machine = (system, core = {}) => ({
	system: { hostname: 'hubio', uptime_s: 60, compositor: false, network: wifi, battery: { percent: 82, charging: false }, ...system },
	core: { list_components: [], list_apps: [], list_tasks: [], list_pending: [], list_hubs: [], audit_tail: [], recent_uses: [], ...core }
});
const status = (page) => page.getByRole('button', { name: /System status/ });
const right = (page) => page.locator('.topbar > div:last-child');

test('at rest the right of the bar is one button; its menu holds the rest', async () => {
	const page = await open(browser, server.url, '/', machine());
	await status(page).locator('svg').waitFor();
	assert.equal(await right(page).locator('button, a').count(), 1);
	assert.doesNotMatch(await status(page).innerText(), /%/);

	await status(page).click();
	const menu = page.getByRole('menu');
	await menu.getByText('wlan0').waitFor();
	await menu.getByText('82 %').waitFor();
	await menu.getByText(/^\d{2}\/\d{2}\/\d{4}$/).waitFor();
	// Grown to the left, inside the window.
	await page.waitForFunction(() => document.querySelector('.menu').getBoundingClientRect().width > 250);
	const box = await menu.boundingBox();
	assert.ok(box.x > 0 && box.x + box.width <= 1440, JSON.stringify(box));

	await page.keyboard.press('Escape');
	await menu.waitFor({ state: 'detached' });

	// From this menu to the logo's, and back: one at a time.
	await status(page).click();
	await page.getByRole('button', { name: 'Go anywhere' }).click();
	await page.getByRole('button', { name: 'Components' }).waitFor();
	await page.waitForFunction(() => document.querySelectorAll('.menu').length === 1);
	await status(page).click();
	await menu.getByText('wlan0').waitFor();
	await page.waitForFunction(() => document.querySelectorAll('.menu').length === 1);

	await menu.getByRole('menuitem', { name: /Settings/ }).click();
	await page.getByRole('dialog').waitFor();
	await page.close();
});

test('a low battery and no network are said in the bar', async () => {
	const page = await open(browser, server.url, '/', machine({ network: { kind: 'none', interface: null }, battery: { percent: 12, charging: false } }));
	await status(page).getByText('12 %').waitFor();
	assert.equal(await status(page).locator('svg').count(), 2);
	await page.close();
});

test('the clock menu shows this week, and the month on a click', async () => {
	const page = await open(browser, server.url, '/', { ...machine(), now: '2026-12-31T12:00:00' });
	await status(page).click();
	const menu = page.getByRole('menu');
	await menu.getByText('31/12/2026').waitFor();
	const days = () => menu.locator('.day').allInnerTexts();
	// Monday 28 December to Sunday 3 January.
	assert.deepEqual(await days(), ['28', '29', '30', '31', '1', '2', '3']);
	assert.equal(await menu.locator('[aria-current=date]').innerText(), '31');

	await menu.getByRole('button', { name: /show the month/ }).click();
	await menu.getByText('Dec 2026').waitFor();
	assert.equal((await days()).length, 35);
	assert.equal((await days())[0], '30');
	await menu.getByRole('button', { name: 'Next month' }).click();
	await menu.getByText('Jan 2027').waitFor();
	assert.equal(await menu.locator('.day:not(.outside)').count(), 31);
	assert.equal(await menu.locator('.day.today').innerText(), '31');

	await menu.getByRole('button', { name: 'Back to this week' }).click();
	assert.equal((await days()).length, 7);
	await page.close();
});

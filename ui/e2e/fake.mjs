// The built interface in a real Chromium, with a fake core and shell behind
// hubio://. Enough to check a flow or a layout; the rendering under Servo is
// checked by hand (docs/essai-servo.md).
import { createReadStream, existsSync } from 'node:fs';
import { createServer } from 'node:http';
import { extname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright-core';

const BUILD = fileURLToPath(new URL('../build/', import.meta.url));
const TYPES = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.svg': 'image/svg+xml', '.json': 'application/json', '.woff2': 'font/woff2' };

export async function serve() {
	if (!existsSync(join(BUILD, 'index.html'))) throw new Error('no ui/build: run "npm run build" first');
	const server = createServer((req, res) => {
		const path = decodeURIComponent(new URL(req.url, 'http://x').pathname);
		const file = join(BUILD, path === '/' ? 'index.html' : path);
		if (!file.startsWith(BUILD) || !existsSync(file)) return res.writeHead(404).end();
		res.writeHead(200, { 'content-type': TYPES[extname(file)] ?? 'application/octet-stream' });
		createReadStream(file).pipe(res);
	});
	await new Promise((ok) => server.listen(0, '127.0.0.1', ok));
	return { url: `http://127.0.0.1:${server.address().port}/`, close: () => server.close() };
}

/** CHROMIUM names the browser; otherwise the machine's Chrome. */
export const launch = () =>
	chromium.launch(process.env.CHROMIUM ? { executablePath: process.env.CHROMIUM } : { channel: 'chrome' });

/** Opens `route` on a machine in `state`: `core` holds the answer to each
 *  method of the core (none: an error, as for an unknown method). What the
 *  page asks to change is played on it, and listed in `window.calls`. */
export async function open(browser, url, route, state, size = { width: 1440, height: 900 }) {
	const page = await browser.newPage({ viewport: size });
	await page.addInitScript((state) => {
		window.calls = [];
		window.machine = state;
		const real = window.fetch;
		const windows = [{ id: 0, title: 'Home', app_id: 'home', home: true, focused: true }];
		const front = (id) => windows.forEach((w) => (w.focused = w.id === id));
		const shell = {
			windows: () => ({ ok: true, available: true, windows, visit: null }),
			launch: (p) => {
				const id = windows.length;
				windows.push({ id, title: p.get('id'), app_id: p.get('id'), home: false, hub: p.get('hub') ?? undefined });
				front(id);
				return { ok: true, result: { view: id } };
			},
			home: () => (front(0), { ok: true }),
			system: () => ({ ok: true, result: state.system ?? null })
		};
		const methods = {
			approve_app: ({ id }) => {
				const app = state.core.list_apps.find((a) => a.id === id);
				app.approved = true;
				for (const r of app.rights) r.granted = true;
				for (const h of Object.values(state.hubs ?? {})) if (h.previews?.[id]) h.previews[id].approved = true;
				return app;
			},
			get_hub: ({ id }) => state.hubs[id],
			preview_hub_member: ({ member }) => state.files[member.target]
		};
		window.fetch = async (input, init) => {
			const u = String(input?.url ?? input);
			if (!u.startsWith('hubio://')) return real(input, init);
			const [, where, action, query] = /^hubio:\/\/([^/]+)\/([^?]*)\??(.*)$/.exec(u);
			const q = new URLSearchParams(query);
			let body;
			if (where === 'shell') {
				if (action !== 'windows') window.calls.push(`${action} ${q.get('id') ?? ''}`.trim());
				body = shell[action]?.(q) ?? { ok: true, result: null };
			} else {
				const params = JSON.parse(q.get('params') ?? 'null');
				if (action === 'approve_app') window.calls.push(`${action} ${params.id}`);
				const result = methods[action] ? methods[action](params) : state.core[action];
				body = result === undefined ? { ok: false, error: `unknown method ${action}` } : { ok: true, result: structuredClone(result) };
			}
			return new Response(JSON.stringify(body), { headers: { 'content-type': 'application/json' } });
		};
	}, state);
	if (state.now) await page.clock.setFixedTime(new Date(state.now));
	await page.goto(`${url}#${route}`);
	return page;
}

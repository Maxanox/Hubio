// The engine's own error pages, bare text on white, said in Hubio's words and
// look. hubio-shell injects this script in every Web page: it does nothing
// unless the page is one of the engine's (servo-default-resources: neterror,
// badcert, crash). No hubio:// address is reachable from a Web page, so the
// colours are written here (they are those of hubio.css).
(() => {
	const STYLE = `
		:root { color-scheme: light dark; --page: #f7f8fa; --ink: #16181d; --soft: #5c6270; --line: #d9dce3; --hover: #eceef2; --main: #16181d; --on-main: #fff; }
		@media (prefers-color-scheme: dark) {
			:root { --page: #111216; --ink: #ececf0; --soft: #9a9ca8; --line: #2e3038; --hover: #1e2026; --main: #ececf0; --on-main: #111216; }
		}
		html, body { margin: 0; height: 100%; background: var(--page); }
		body { display: flex; align-items: center; justify-content: center; color: var(--ink); font: 15px/1.55 Inter, system-ui, sans-serif; }
		main { box-sizing: border-box; width: 100%; max-width: 30rem; padding: 2rem; }
		h1 { margin: 0 0 0.5rem; font-size: 1.375rem; line-height: 1.3; font-weight: 600; overflow-wrap: anywhere; }
		p { margin: 0; color: var(--soft); }
		.actions { display: flex; gap: 0.5rem; margin: 1.5rem 0; }
		button { font: inherit; font-size: 0.875rem; font-weight: 500; padding: 0.5rem 0.875rem; border-radius: 0.5rem; border: 1px solid var(--line); background: transparent; color: var(--ink); cursor: pointer; }
		button:hover { background: var(--hover); }
		button.main { background: var(--main); border-color: var(--main); color: var(--on-main); }
		.reason { font-size: 0.8125rem; overflow-wrap: anywhere; }
	`;

	function make(tag, text, name) {
		const node = document.createElement(tag);
		if (text) node.textContent = text;
		if (name) node.className = name;
		return node;
	}

	function button(text, act, main) {
		const node = make('button', text, main ? 'main' : '');
		node.addEventListener('click', act);
		return node;
	}

	/** What happened, for a person: [title, what to do]. */
	function explain(reason) {
		const site = location.hostname || 'This page';
		if (/too many redirects|redirect failed/i.test(reason))
			return [`${site} sends you round in circles`, 'The site keeps redirecting this page. Trying later may help.'];
		if (/policy|mixed content|nosniff|bad port/i.test(reason))
			return ['This page was blocked', `${site} or Hubio's security rules do not let it open here.`];
		if (/decompression/i.test(reason))
			return ["This page can't be read", `What ${site} sent is damaged. Try again.`];
		return [`Can't reach ${site}`, 'Check the address and your connection. The site may also be down for now.'];
	}

	function show([title, text], actions, reason) {
		const main = make('main');
		const row = make('div', '', 'actions');
		row.append(...actions);
		main.append(make('h1', title), make('p', text), row);
		if (reason) main.append(make('p', reason, 'reason'));
		document.head.append(make('style', STYLE));
		document.body.replaceChildren(main);
		document.title = title;
	}

	const again = () => button('Try again', () => location.reload(), true);
	const back = (main) => button('Go back', () => history.back(), main);

	addEventListener('DOMContentLoaded', () => {
		const first = document.body?.firstElementChild;
		if (first?.tagName !== 'P') return;
		const said = first.textContent.trim();
		const network = 'Could not load the requested page: ';
		if (document.title === 'Error loading page' && said.startsWith(network)) {
			const reason = said.slice(network.length);
			show(explain(reason), history.length > 1 ? [again(), back()] : [again()], reason);
		} else if (document.title === 'Certificate error' && document.getElementById('allow')) {
			// The engine's own button: it alone knows how to accept the certificate.
			const allow = document.getElementById('allow');
			allow.textContent = 'Continue anyway';
			const actions = history.length > 1 ? [back(true)] : [];
			if (allow.style.display !== 'none') actions.push(allow);
			show(
				[
					`${location.hostname} can't prove who it is`,
					'Its certificate is not valid. Someone could be posing as this site to read what you type: do not give it a password or a card number.'
				],
				actions,
				said
			);
		} else if (said === 'Servo crashed!') {
			show(['This page stopped working', 'The rest of Hubio is fine. Load the page again to go on.'], [again()]);
		}
	});
})();

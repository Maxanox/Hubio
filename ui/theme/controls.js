// La liste d'options d'un <select>, que Servo laisse à l'embarqueur, dessinée
// ici dans la page. hubio-shell injecte ce script (et controls.css, qui
// habille la liste) dans chaque fenêtre, accueil et apps : la page ne change
// pas son HTML. Le <select> reste l'élément natif : sa valeur, ses
// événements input/change et les liaisons des frameworks fonctionnent tels
// quels.
(() => {
	if (window.__hubioControls) return;
	window.__hubioControls = true;

	const GAP = 4;
	const MARGIN = 8;

	/** La liste ouverte : { select, menu, items: [{ node, option, disabled }], active }. */
	let open = null;

	/** Un <select> à choix unique en liste déroulante (pas une liste à plat). */
	function dropdown(target) {
		const select = target instanceof Element ? target.closest('select') : null;
		if (!select || select.multiple || select.size > 1 || select.disabled) return null;
		return select;
	}

	function setActive(index) {
		if (!open) return;
		open.items.forEach((item, i) => item.node.classList.toggle('active', i === index));
		open.active = index;
		const item = open.items[index];
		if (!item) return;
		const menu = open.menu;
		const top = item.node.offsetTop;
		const bottom = top + item.node.offsetHeight;
		if (top < menu.scrollTop) menu.scrollTop = top - GAP;
		else if (bottom > menu.scrollTop + menu.clientHeight) menu.scrollTop = bottom - menu.clientHeight + GAP;
	}

	/** Le prochain choix possible à partir de `from`, dans le sens `step`. */
	function nextEnabled(from, step) {
		if (!open) return -1;
		for (let i = from; i >= 0 && i < open.items.length; i += step) {
			if (!open.items[i].disabled) return i;
		}
		return -1;
	}

	function place(select, menu) {
		const rect = select.getBoundingClientRect();
		const width = document.documentElement.clientWidth;
		const height = document.documentElement.clientHeight;
		menu.style.minWidth = `${rect.width}px`;
		menu.style.maxWidth = `${width - 2 * MARGIN}px`;
		menu.style.maxHeight = 'none';
		menu.style.left = '0px';
		menu.style.top = '0px';
		const wanted = menu.offsetHeight;
		const below = height - rect.bottom - GAP - MARGIN;
		const above = rect.top - GAP - MARGIN;
		const up = wanted > below && above > below;
		const room = Math.max(up ? above : below, 96);
		const shown = Math.min(wanted, room);
		menu.style.maxHeight = `${room}px`;
		menu.style.top = `${up ? rect.top - GAP - shown : rect.bottom + GAP}px`;
		const left = Math.min(rect.left, width - MARGIN - menu.offsetWidth);
		menu.style.left = `${Math.max(MARGIN, left)}px`;
	}

	function show(select) {
		close();
		const menu = document.createElement('div');
		menu.className = 'hubio-select-menu';
		menu.setAttribute('role', 'listbox');
		const items = [];
		const addOption = (option, group) => {
			const disabled = option.disabled || Boolean(group && group.disabled);
			const node = document.createElement('div');
			node.className = 'hubio-select-option';
			node.setAttribute('role', 'option');
			if (group) node.classList.add('grouped');
			if (disabled) node.classList.add('disabled');
			if (option.selected) node.classList.add('selected');
			const label = document.createElement('span');
			label.className = 'label';
			label.textContent = option.label || option.textContent || '';
			const mark = document.createElement('span');
			mark.className = 'mark';
			node.append(label, mark);
			menu.appendChild(node);
			items.push({ node, option, disabled });
		};
		for (const child of select.children) {
			if (child instanceof HTMLOptGroupElement) {
				const group = document.createElement('div');
				group.className = 'hubio-select-group';
				group.textContent = child.label;
				menu.appendChild(group);
				for (const option of child.children) {
					if (option instanceof HTMLOptionElement) addOption(option, child);
				}
			} else if (child instanceof HTMLOptionElement && !child.hidden) {
				addOption(child, null);
			}
		}
		if (items.length === 0) return;
		document.body.appendChild(menu);
		place(select, menu);
		open = { select, menu, items, active: -1 };
		select.setAttribute('aria-expanded', 'true');
		const selected = items.findIndex((item) => item.option.selected);
		setActive(selected >= 0 ? selected : nextEnabled(0, 1));
	}

	function close() {
		if (!open) return;
		open.menu.remove();
		open.select.removeAttribute('aria-expanded');
		open = null;
	}

	function choose(index) {
		if (!open) return;
		const { select, items } = open;
		const item = items[index];
		if (!item || item.disabled) return;
		close();
		if (!item.option.selected) {
			item.option.selected = true;
			select.dispatchEvent(new Event('input', { bubbles: true }));
			select.dispatchEvent(new Event('change', { bubbles: true }));
		}
		select.focus();
	}

	function itemAt(target) {
		if (!open || !(target instanceof Node)) return -1;
		return open.items.findIndex((item) => item.node.contains(target));
	}

	// Le clic qui a fermé la liste ne doit pas la rouvrir aussitôt.
	let closedBy = null;

	document.addEventListener(
		'mousedown',
		(event) => {
			closedBy = null;
			if (open && !open.menu.contains(event.target)) {
				closedBy = open.select;
				close();
			} else if (open) {
				// Le focus reste sur le <select>.
				event.preventDefault();
			}
		},
		true
	);

	document.addEventListener(
		'click',
		(event) => {
			if (open && open.menu.contains(event.target)) {
				event.preventDefault();
				event.stopPropagation();
				const index = itemAt(event.target);
				if (index >= 0) choose(index);
				return;
			}
			const select = dropdown(event.target);
			if (!select) return;
			// Sans ça, Servo demande la liste à l'embarqueur, qui n'en dessine pas.
			event.preventDefault();
			if (closedBy === select) closedBy = null;
			else show(select);
		},
		true
	);

	document.addEventListener(
		'mousemove',
		(event) => {
			const index = itemAt(event.target);
			if (index >= 0 && index !== open.active && !open.items[index].disabled) setActive(index);
		},
		true
	);

	document.addEventListener(
		'keydown',
		(event) => {
			if (!open) {
				const select = dropdown(event.target);
				if (!select || event.ctrlKey || event.metaKey || event.altKey) return;
				if (['Enter', ' ', 'ArrowDown', 'ArrowUp'].includes(event.key)) {
					event.preventDefault();
					show(select);
				}
				return;
			}
			const last = open.items.length - 1;
			let handled = true;
			if (event.key === 'ArrowDown') {
				const next = nextEnabled(open.active + 1, 1);
				if (next >= 0) setActive(next);
			} else if (event.key === 'ArrowUp') {
				const previous = nextEnabled(open.active - 1, -1);
				if (previous >= 0) setActive(previous);
			} else if (event.key === 'Home') {
				setActive(nextEnabled(0, 1));
			} else if (event.key === 'End') {
				setActive(nextEnabled(last, -1));
			} else if (event.key === 'Enter' || event.key === ' ') {
				choose(open.active);
			} else if (event.key === 'Escape') {
				close();
			} else if (event.key === 'Tab') {
				close();
				handled = false;
			} else {
				handled = false;
			}
			if (handled) {
				event.preventDefault();
				event.stopPropagation();
			}
		},
		true
	);

	document.addEventListener(
		'scroll',
		(event) => {
			if (open && !open.menu.contains(event.target)) close();
		},
		true
	);
	document.addEventListener(
		'focusout',
		(event) => {
			if (open && event.target === open.select) close();
		},
		true
	);

	window.addEventListener('resize', close);
	window.addEventListener('blur', close);
	window.addEventListener('pagehide', close);
})();

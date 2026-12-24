// Carries out what Super+K offers on the OS itself (commands.ts).

import { goto } from '$app/navigation';
import { resolve } from '$app/paths';
import { appearance } from '#lib/appearance.svelte.js';
import { PLACES, TOOLS } from '#lib/components/bar/places.js';
import { core, type InterfacePreferences } from '#lib/core.js';
import { files, TRASH } from '#lib/files.svelte.js';
import { breadcrumb, MACHINE_MENU } from '#lib/breadcrumb.svelte.js';
import { machine } from '#lib/machine.svelte.js';
import { reduceMotion } from '#lib/motion.js';
import { pulse } from '#lib/pulse.svelte.js';
import { shell } from '#lib/shell.js';
import { session } from '#lib/session.svelte.js';

export async function change(prefs: Partial<InterfacePreferences>) {
	try {
		const kept = (await core.setInterface(prefs)).interface;
		reduceMotion(kept.reduce_motion);
	} catch (e) {
		session.error = (e as Error).message;
	}
}

export async function runCommand(id: string): Promise<void> {
	const [kind, name] = [id.slice(0, id.indexOf(':')), id.slice(id.indexOf(':') + 1)];
	// Settings take Hubio's place, over the same page.
	if (kind === 'settings') return session.openSettings(name);
	if (kind === 'place') {
		session.closeWithoutReturn();
		if (name === 'trash') void files.go(TRASH);
		const to = name === 'trash' ? '/files' : PLACES.find((p) => p.id === name)?.route ?? TOOLS.find((t) => t.id === name)?.route;
		if (to) await goto(resolve(to));
		return;
	}
	switch (name) {
		case 'dark':
		case 'light':
		case 'auto':
			session.closeModal();
			return void (await appearance.change({ theme: name }).catch((e: Error) => (session.error = e.message)));
		case 'still':
		case 'motion':
			session.closeModal();
			return change({ reduce_motion: name === 'still' });
		case 'machine':
		case 'wifi':
			session.closeModal();
			machine.showNetworks = name === 'wifi';
			return void (await breadcrumb.open(MACHINE_MENU));
		case 'capture':
			session.closeModal();
			// Once Hubio is out of the picture.
			await new Promise((done) => setTimeout(done, 350));
			return void shell.capture().catch(() => {});
		case 'calm':
		case 'uncalm':
			session.closeModal();
			return void pulse.calm(name === 'calm');
		case 'folder':
		case 'text':
			session.closeWithoutReturn();
			await goto(resolve('/files'));
			if (files.inTrash) await files.go('~');
			return files.make(name);
	}
}

// The machine itself (docs/machine.md): sound, brightness, Wi-Fi, what is
// busy. Read when its menu is open, and when a key of the keyboard asks.

import { pulse } from './pulse.svelte.js';
import { shell, type MachineInfo, type MachineLoad, type MachineSetting, type WifiNetwork } from './shell.js';

/** How much one press of a key changes. */
const STEP = 5;
/** Points of the processor's curve: two minutes, one every two seconds. */
const CURVE = 60;

export type MachineKey = 'louder' | 'quieter' | 'mute' | 'brighter' | 'dimmer';

class Machine {
	info: MachineInfo | null = $state(null);
	load: MachineLoad | null = $state(null);
	curve: number[] = $state([]);
	networks: WifiNetwork[] | null = $state(null);
	/** The menu opens on the networks. */
	showNetworks = $state(false);
	error = $state('');
	/** The network being joined. */
	joining = $state('');

	/** A slider sends its last value only, one at a time. */
	#next = new Map<MachineSetting, string | number>();
	#sending = false;

	async read() {
		// What is being set is ahead of what the machine says.
		if (this.#sending) return;
		try {
			const info = await shell.machine();
			if (!this.#sending) this.info = info;
		} catch {
			// Outside the shell: nothing to show.
		}
	}

	async readLoad() {
		try {
			this.load = await shell.machineLoad();
			this.curve = [...this.curve, this.load.processor].slice(-CURVE);
		} catch {
			// The next reading will say.
		}
	}

	/** Follows the machine while its menu is open. */
	watch(): () => void {
		this.error = '';
		void this.read();
		void this.readLoad();
		const load = setInterval(() => void this.readLoad(), 2000);
		const info = setInterval(() => void this.read(), 5000);
		return () => {
			clearInterval(load);
			clearInterval(info);
		};
	}

	async readNetworks() {
		try {
			this.networks ??= await shell.wifiNetworks();
			this.networks = await shell.wifiNetworks(true);
		} catch (e) {
			this.error = (e as Error).message;
		}
	}

	async set(what: 'volume' | 'brightness' | 'muted', to: number | boolean) {
		const info = this.info;
		if (!info) return;
		if (what === 'brightness') info.brightness = to as number;
		else if (info.sound)
			info.sound =
				what === 'muted' ? { ...info.sound, muted: to as boolean } : { percent: to as number, muted: to === 0 };
		this.#next.set(what, typeof to === 'boolean' ? (to ? 'on' : 'off') : Math.round(to));
		if (this.#sending) return;
		this.#sending = true;
		try {
			while (this.#next.size) {
				const [key, value] = this.#next.entries().next().value!;
				this.#next.delete(key);
				await shell.machineSet(key, value);
			}
			this.error = '';
		} catch (e) {
			this.#next.clear();
			this.error = (e as Error).message;
		} finally {
			this.#sending = false;
		}
		if (this.error) await this.read();
	}

	async setWifi(on: boolean) {
		await this.#do(() => shell.machineSet('wifi', on ? 'on' : 'off'));
		this.networks = null;
		// The card takes a moment to look around.
		if (on) setTimeout(() => void this.readNetworks(), 2500);
	}

	/** Joins a network; true once it is on it. */
	async join(name: string, password?: string): Promise<boolean> {
		this.joining = name;
		const ok = await this.#do(() => shell.machineSet('network', name, password));
		this.joining = '';
		if (ok) void this.readNetworks();
		return ok;
	}

	power = (what: 'sleep' | 'restart' | 'shutdown') => this.#do(() => shell.machineSet('power', what));

	async #do(run: () => Promise<unknown>): Promise<boolean> {
		this.error = '';
		try {
			await run();
		} catch (e) {
			this.error = (e as Error).message;
		}
		await this.read();
		return !this.error;
	}

	/** A key of the keyboard: set at once, and shown in Pulse. */
	async key(key: MachineKey) {
		if (!this.info) await this.read();
		const { sound, brightness } = this.info ?? {};
		if (key === 'brighter' || key === 'dimmer') {
			if (brightness == null) return;
			const to = Math.min(100, Math.max(STEP, brightness + (key === 'brighter' ? STEP : -STEP)));
			void this.set('brightness', to);
			return this.#say('Brightness', 'brightness', to);
		}
		if (!sound) return;
		if (key === 'mute') {
			void this.set('muted', !sound.muted);
			return this.#say(sound.muted ? 'Sound' : 'Sound off', sound.muted ? 'sound' : 'muted', sound.muted ? sound.percent : 0);
		}
		const to = Math.min(100, Math.max(0, sound.percent + (key === 'louder' ? STEP : -STEP)));
		void this.set('volume', to);
		this.#say(to ? 'Sound' : 'Sound off', to ? 'sound' : 'muted', to);
	}

	#say(text: string, icon: string, percent: number) {
		pulse.say({
			key: 'machine',
			class: 'message',
			rank: 0,
			takes_bar: true,
			kind: 'machine',
			source: { kind: 'hubio' },
			icon,
			tone: 'neutral',
			parts: [{ text }],
			progress: percent / 100,
			duration_ms: 1600
		});
	}
}

export const machine = new Machine();

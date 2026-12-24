// What to paste in an agent's own settings so that it connects to Hubio
// (Settings › Connected agents, docs/connected-agents.md).
import type { Connections } from '#lib/core.js';

type Service = Connections['service'];

export interface Snippet {
	id: string;
	label: string;
	/** Where it goes. */
	where: string;
	text: string;
}

export function snippets(service: Service, token: string): Snippet[] {
	const out: Snippet[] = [];
	// Windows reaches a program that runs in WSL through localhost.
	const url = service.url?.replace('127.0.0.1', 'localhost');
	if (url) {
		out.push({
			id: 'code',
			label: 'Claude Code',
			where: service.distro
				? 'Run this in a terminal, in Windows or in WSL: wherever you use Claude Code.'
				: 'Run this in a terminal.',
			text: `claude mcp add --scope user --transport http hubio ${url} --header "Authorization: Bearer ${token}"`
		});
	}
	if (service.command.length) {
		const [command, ...args] = service.command;
		const server = service.distro
			? {
					command: 'wsl.exe',
					args: ['-d', service.distro, '-e', command, ...args],
					// WSLENV names the variables that Windows hands over to Linux.
					env: { HUBIO_TOKEN: token, WSLENV: 'HUBIO_TOKEN' }
				}
			: { command, args, env: { HUBIO_TOKEN: token } };
		out.push({
			id: 'desktop',
			label: 'Claude Desktop',
			where:
				'In Claude: Settings › Developer › Edit Config. Paste this in claude_desktop_config.json (if “mcpServers” is already there, add only “hubio” to it), then quit and reopen Claude.',
			text: JSON.stringify({ mcpServers: { hubio: server } }, null, 2)
		});
	}
	if (url) {
		out.push({
			id: 'other',
			label: 'Another agent',
			where: 'Any MCP client that runs on this computer: Streamable HTTP, with this header.',
			text: `${url}\nAuthorization: Bearer ${token}`
		});
	}
	return out;
}

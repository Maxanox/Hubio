import adapter from '@sveltejs/adapter-static';
import { sveltekit } from '@sveltejs/kit/vite';
import tailwindcss from '@tailwindcss/vite';
import { defineConfig } from 'vite';

// L'interface est une application monopage, compilée en fichiers statiques
// (build/) que hubio-shell sert par hubio://ui/. Pas de serveur Node à
// l'exécution : seul le build dépend de Node.
export default defineConfig({
	plugins: [
		tailwindcss(),
		sveltekit({
			compilerOptions: {
				runes: ({ filename }) =>
					filename.split(/[/\\]/).includes('node_modules') ? undefined : true
			},
			adapter: adapter({ pages: 'build', assets: 'build', fallback: 'index.html' }),
			// Routeur par le fragment (hubio://ui/#/apps) : Servo, comme le veut
			// la norme, refuse history.pushState vers un autre chemin sur un
			// schéma qui n'est pas http(s). Avec le routeur par chemin, chaque
			// passage d'une page à l'autre rechargeait toute l'interface (écran
			// vide, JS relu, données relues). Par le fragment, seul le contenu
			// de la page change : passage instantané.
			router: { type: 'hash' }
		})
	]
});

// Writes crates/hubio-icons/data/*.tsv: every Lucide and Phosphor icon, with
// its search words and its drawing, one icon per line
// (name, other names, words, drawings). To update the sets:
//
//   npm i --prefix /tmp/icons lucide-static @phosphor-icons/core
//   node scripts/icons.mjs /tmp/icons/node_modules
//
// Then `cargo test -p hubio-icons -p hubio-core widget`.
import { copyFileSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';

const modules = process.argv[2];
if (!modules) throw new Error('usage: node scripts/icons.mjs <node_modules>');
const out = new URL('../crates/hubio-icons/data/', import.meta.url).pathname;

/** What is inside the <svg>, on one line. */
const inner = (file) =>
	readFileSync(file, 'utf8')
		.replace(/<!--.*?-->/gs, '')
		.replace(/^\s*<svg[^>]*>/, '')
		.replace(/<\/svg>\s*$/, '')
		.replace(/\s+/g, ' ')
		.replace(/ ?(\/?>) ?/g, '$1')
		.trim();

/** Search words: lower case, one space between, each once, without the name's own. */
const words = (name, tags) => {
	const own = new Set(name.split('-'));
	const all = tags.flatMap((t) => t.toLowerCase().replace(/[^a-z0-9]+/g, ' ').trim().split(' '));
	return [...new Set(all)].filter((w) => w && !own.has(w)).join(' ');
};

const lucide = join(modules, 'lucide-static');
const tags = JSON.parse(readFileSync(join(lucide, 'tags.json'), 'utf8'));
const files = readdirSync(join(lucide, 'icons'))
	.map((f) => f.replace(/\.svg$/, ''))
	.sort();
const names = files.filter((n) => n in tags);
// A renamed icon keeps a file under its old name, without tags: the name still
// works, and leads to the current one.
const drawn = new Map(files.map((n) => [n, inner(join(lucide, 'icons', `${n}.svg`))]));
const old = new Map();
for (const n of files) {
	if (n in tags) continue;
	const now = names.find((m) => drawn.get(m) === drawn.get(n));
	if (now) old.set(now, [...(old.get(now) ?? []), n]);
}
writeFileSync(
	join(out, 'lucide.tsv'),
	names.map((n) => [n, (old.get(n) ?? []).join(' '), words(n, tags[n]), drawn.get(n)].join('\t') + '\n').join('')
);
copyFileSync(join(lucide, 'LICENSE'), join(out, 'lucide-LICENSE'));

const phosphor = join(modules, '@phosphor-icons/core');
const { icons } = await import(pathToFileURL(join(phosphor, 'dist/index.mjs')).href);
const drawing = (name, weight) =>
	inner(join(phosphor, 'assets', weight, weight === 'regular' ? `${name}.svg` : `${name}-${weight}.svg`));
const lines = icons
	.map((i) => [
		i.name,
		i.alias?.name ?? '',
		words(i.name, [...i.tags.filter((t) => !t.startsWith('*')), ...i.categories]),
		...['regular', 'bold', 'fill', 'duotone'].map((w) => drawing(i.name, w))
	])
	.sort((a, b) => (a[0] < b[0] ? -1 : 1));
writeFileSync(join(out, 'phosphor.tsv'), lines.map((l) => l.join('\t') + '\n').join(''));
copyFileSync(join(phosphor, 'LICENSE'), join(out, 'phosphor-LICENSE'));

console.log(`lucide ${names.length}, phosphor ${lines.length}`);

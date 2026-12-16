<script lang="ts">
	// Une brique d'un widget, et ses enfants. Le cœur a vérifié l'arbre
	// (types, bornes, contraste) : ici on le dessine, en HTML et SVG simples,
	// ce que Servo sait rendre (pas de -webkit-line-clamp ni d'aspect-ratio).
	import Brick from './Brick.svelte';
	import { ICONES } from './icons.js';
	import { cadre, couleur, flex, GRAISSES, heure, remplissage, type WidgetNode } from './widget.js';
	import { n as numero } from '#lib/svg-numero.js';

	let { node, now }: { node: WidgetNode; now: number } = $props();

	const num = (k: string, d: number) => (typeof node[k] === 'number' ? (node[k] as number) : d);
	const kids = $derived(node.children ?? []);

	// Le texte : une ligne coupée par « … », ou plusieurs lignes bornées en hauteur.
	function texte(n: WidgetNode): string {
		const size = typeof n.size === 'number' ? n.size : 15;
		const lines = typeof n.lines === 'number' ? n.lines : 0;
		const s = [
			`font-size: ${size}px`,
			`line-height: ${size >= 28 ? 1.1 : 1.25}`,
			`font-weight: ${GRAISSES[(n.weight as string) ?? 'regular'] ?? 400}`,
			`color: ${couleur(n.color)}`,
			`text-align: ${n.align === 'end' ? 'right' : n.align === 'center' ? 'center' : 'left'}`
		];
		if (n.font === 'mono') s.push('font-family: var(--hb-font-mono)');
		if (n.tabular) s.push('font-variant-numeric: tabular-nums');
		if (n.strike) s.push('text-decoration: line-through');
		if (lines === 1) s.push('white-space: nowrap', 'overflow: hidden', 'text-overflow: ellipsis');
		else if (lines > 1) s.push(`max-height: ${(lines * size * (size >= 28 ? 1.1 : 1.25)).toFixed(1)}px`, 'overflow: hidden');
		return s.join('; ');
	}

	// Un tracé : ses pas, du cadre 0..1 au viewBox 0..100.
	// Le cœur a vérifié les pas ; on ne garde quand même que M L Q C Z et
	// des nombres finis (une carte relue d'un vieux fichier, par exemple).
	function trace(d: unknown): string {
		if (!Array.isArray(d)) return '';
		return d
			.filter((s): s is unknown[] => Array.isArray(s) && ['M', 'L', 'Q', 'C', 'Z'].includes(s[0] as string))
			.map(([c, ...p]) => c + p.map((x) => (Number.isFinite(x) ? ((x as number) * 100).toFixed(2) : '0')).join(' '))
			.join(' ');
	}

	// Un graphique : les valeurs ramenées entre 0 et 1.
	const serie = $derived.by(() => {
		if (node.type !== 'chart') return [];
		const d = node.data as number[];
		const lo = typeof node.min === 'number' ? node.min : Math.min(0, ...d);
		const hi = typeof node.max === 'number' ? node.max : Math.max(...d);
		const span = hi - lo || 1;
		return d.map((v) => Math.max(0, Math.min(1, (v - lo) / span)));
	});
	const ligne = $derived(
		serie.map((v, i) => `${((i / Math.max(1, serie.length - 1)) * 100).toFixed(2)},${(100 - v * 100).toFixed(2)}`).join(' ')
	);
	const id = numero();
	// Une brique qu'on touche : `a:<action>` ou `i:<repère>`, lu par
	// Widget.svelte au clic (un seul écouteur pour tout le widget).
	const touche = $derived(
		typeof node.action === 'string' ? 'a:' + node.action : typeof node.item === 'string' ? 'i:' + node.item : undefined
	);
	const chiffre = (v: number) => v.toLocaleString('en-GB', { maximumFractionDigits: 2 });
</script>

{#if node.type === 'stack'}
	{@const dir = node.dir ?? 'v'}
	{#if dir === 'z'}
		<div class="z" style="{cadre(node)}" data-touche={touche}>
			{#each kids as c, i (i)}
				<div class="calque" style="place-self: {flex(node.align ?? 'center')}"><Brick node={c} {now} /></div>
			{/each}
		</div>
	{:else}
		<div
			class="pile"
			data-touche={touche}
			style="flex-direction: {dir === 'h' ? 'row' : 'column'}; gap: {num('gap', 0)}px; align-items: {flex(node.align ?? 'stretch')}; justify-content: {flex(node.justify ?? 'start')}; {cadre(node)}"
		>
			{#each kids as c, i (i)}<Brick node={c} {now} />{/each}
		</div>
	{/if}
{:else if node.type === 'grid'}
	<div class="grille" data-touche={touche} style="grid-template-columns: repeat({num('columns', 2)}, minmax(0, 1fr)); gap: {num('gap', 0)}px; {cadre(node)}">
		{#each kids as c, i (i)}<Brick node={c} {now} />{/each}
	</div>
{:else if node.type === 'spacer'}
	<div style="flex: {num('grow', 1)} 1 0; {cadre(node)}" data-touche={touche}></div>
{:else if node.type === 'text'}
	<span class="texte" style="{texte(node)}; {cadre(node)}" data-touche={touche}>{node.text}</span>
{:else if node.type === 'time'}
	<span class="texte" style="{texte(node)}; {cadre(node)}" data-touche={touche}>{heure(node.at as number, node.style ?? 'countdown', now)}</span>
{:else if node.type === 'icon'}
	{@const Icone = ICONES[node.name as string]}
	<span class="icone" style={cadre(node)} data-touche={touche}>
		{#if Icone}<Icone size={num('size', 20)} color={couleur(node.color)} data-n={id} />{/if}
	</span>
{:else if node.type === 'shape'}
	<div
		data-touche={touche}
		style="background: {remplissage(node.fill) ?? 'transparent'}; {node.stroke ? `border: ${num('stroke_width', 1)}px solid ${couleur(node.stroke)};` : ''} border-radius: {node.shape === 'circle' ? '50%' : node.shape === 'capsule' ? '9999px' : '0'}; box-sizing: border-box; {cadre(node, { width: '100%', height: '100%' })}"
	></div>
{:else if node.type === 'path'}
	<svg class="trace" data-touche={touche} viewBox="0 0 100 100" preserveAspectRatio="none" style={cadre(node, { width: '100%', height: '100%' })} data-n={id}>
		<path
			d={trace(node.d)}
			fill={node.fill ? couleur(node.fill) : 'none'}
			stroke={node.stroke ? couleur(node.stroke) : 'none'}
			stroke-width={num('stroke_width', 2)}
			stroke-linecap={(node.cap as 'round' | 'butt' | 'square') ?? 'round'}
			stroke-linejoin="round"
			stroke-dasharray={Array.isArray(node.dash) ? node.dash.join(' ') : undefined}
			vector-effect="non-scaling-stroke"
		/>
	</svg>
{:else if node.type === 'ring'}
	{@const taille = num('size', 64)}
	{@const ep = num('thickness', 6)}
	{@const r = (taille - ep) / 2}
	{@const tour = 2 * Math.PI * r}
	<div class="anneau" data-touche={touche} style="width: {taille}px; height: {taille}px; {cadre(node)}">
		<svg width={taille} height={taille} viewBox="0 0 {taille} {taille}" data-n={id}>
			<circle cx={taille / 2} cy={taille / 2} {r} fill="none" stroke={couleur(node.track, 'rgba(255, 255, 255, 0.1)')} stroke-width={ep} />
			<circle
				cx={taille / 2}
				cy={taille / 2}
				{r}
				fill="none"
				stroke={couleur(node.color, 'rgb(142, 150, 255)')}
				stroke-width={ep}
				stroke-linecap="round"
				stroke-dasharray="{(num('value', 0) * tour).toFixed(2)} {tour.toFixed(2)}"
				transform="rotate(-90 {taille / 2} {taille / 2})"
			/>
		</svg>
		{#if kids.length > 0}
			<div class="centre">{#each kids as c, i (i)}<Brick node={c} {now} />{/each}</div>
		{/if}
	</div>
{:else if node.type === 'bar'}
	{@const ep = num('thickness', 6)}
	<div class="piste" data-touche={touche} style="height: {ep}px; background: {remplissage(node.track) ?? 'rgba(255, 255, 255, 0.1)'}; {cadre(node)}">
		<div style="width: {(num('value', 0) * 100).toFixed(1)}%; height: 100%; border-radius: 9999px; background: {remplissage(node.color) ?? 'rgb(142, 150, 255)'}"></div>
	</div>
{:else if node.type === 'chart'}
	{@const labels = (node.labels as string[] | undefined) ?? []}
	{@const c = couleur(node.color, 'rgb(142, 150, 255)')}
	<div class="graphique" data-touche={touche} style={cadre(node, { height: '100%' })}>
		{#if (node.kind ?? 'bars') === 'bars'}
			<div class="barres">
				{#each serie as v, i (i)}
					<div class="colonne" style="opacity: {typeof node.highlight === 'number' && node.highlight !== i ? 0.45 : 1}">
						{#if node.values}<span class="valeur">{chiffre((node.data as number[])[i])}</span>{/if}
						<div class="barre" style="height: {Math.max(2, v * 100).toFixed(1)}%; background: {remplissage(node.color) ?? c}"></div>
					</div>
				{/each}
			</div>
		{:else}
			<!-- Servo donne à un <svg> en flex sa taille intrinsèque : il remplit
			     une boîte placée en absolu. -->
			<div class="cadre-courbe">
				<svg class="courbe" width="100%" height="100%" viewBox="0 0 100 100" preserveAspectRatio="none" data-n={id}>
					{#if node.kind === 'area'}
						<polygon points="0,100 {ligne} 100,100" fill={c} fill-opacity="0.22" />
					{/if}
					<polyline points={ligne} fill="none" stroke={c} stroke-width="2" stroke-linejoin="round" stroke-linecap="round" vector-effect="non-scaling-stroke" />
				</svg>
			</div>
		{/if}
		{#if labels.length > 0}
			<div class="etiquettes">
				{#each labels as l, i (i)}<span>{l}</span>{/each}
			</div>
		{/if}
	</div>
{:else if node.type === 'dots'}
	{@const data = node.data as (number | null)[]}
	{@const plein = couleur(node.color, 'rgb(142, 150, 255)')}
	{@const vide = couleur(node.empty, 'rgba(255, 255, 255, 0.12)')}
	<div class="points" data-touche={touche} style="grid-template-columns: repeat({num('columns', Math.min(7, data.length))}, minmax(0, 1fr)); gap: {num('gap', 3)}px; {cadre(node)}">
		{#each data as v, i (i)}
			<span class="case">
				{#if v !== null}
					<span
						class="marque"
						style="background: {v > 0 ? plein : vide}; opacity: {v > 0 ? Math.max(0.3, v) : 1}; border-radius: {node.shape === 'square' ? '22%' : '50%'}; {node.today === i ? 'box-shadow: 0 0 0 2px rgb(236, 237, 241);' : ''}"
					></span>
				{/if}
			</span>
		{/each}
	</div>
{/if}

<style>
	[data-touche] {
		cursor: pointer;
	}
	.pile {
		display: flex;
		min-width: 0;
		min-height: 0;
		box-sizing: border-box;
	}
	.z {
		display: grid;
		min-width: 0;
		box-sizing: border-box;
	}
	.calque {
		grid-area: 1 / 1;
		display: flex;
		min-width: 0;
	}
	.grille {
		display: grid;
		min-width: 0;
		box-sizing: border-box;
	}
	.texte {
		display: block;
		min-width: 0;
		overflow-wrap: anywhere;
	}
	.icone {
		display: inline-flex;
		flex: none;
	}
	.trace {
		display: block;
		overflow: visible;
	}
	.anneau {
		position: relative;
		display: grid;
		place-items: center;
		flex: none;
	}
	.anneau svg {
		grid-area: 1 / 1;
	}
	.centre {
		grid-area: 1 / 1;
		display: flex;
		flex-direction: column;
		align-items: center;
	}
	.piste {
		width: 100%;
		border-radius: 9999px;
		overflow: hidden;
		flex: none;
	}
	.graphique {
		display: flex;
		flex-direction: column;
		gap: 4px;
		min-width: 0;
		min-height: 2.5rem;
	}
	.barres {
		display: flex;
		align-items: flex-end;
		gap: 4px;
		flex: 1;
		min-height: 0;
	}
	.colonne {
		display: flex;
		flex-direction: column;
		justify-content: flex-end;
		align-items: center;
		flex: 1;
		height: 100%;
		min-width: 0;
	}
	.barre {
		width: 100%;
		border-radius: 4px 4px 2px 2px;
	}
	.valeur {
		font-size: 11px;
		color: rgb(160, 163, 175);
		margin-bottom: 2px;
	}
	.cadre-courbe {
		position: relative;
		flex: 1;
		width: 100%;
		min-height: 0;
	}
	.courbe {
		position: absolute;
		left: 0;
		top: 0;
		width: 100%;
		height: 100%;
		overflow: visible;
	}
	.etiquettes {
		display: flex;
		gap: 4px;
	}
	.etiquettes span {
		flex: 1;
		min-width: 0;
		text-align: center;
		font-size: 11px;
		color: rgb(160, 163, 175);
		white-space: nowrap;
		overflow: hidden;
	}
	/* Les rangs ne s'étirent pas : une case reste carrée. */
	.points {
		display: grid;
		align-content: start;
		align-items: start;
		min-width: 0;
	}
	/* Une case carrée sans aspect-ratio : la marge haute en % suit la largeur. */
	.case {
		position: relative;
		display: block;
		padding-top: 100%;
	}
	.marque {
		position: absolute;
		inset: 0;
	}
</style>

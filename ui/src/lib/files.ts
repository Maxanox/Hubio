// What the Files page knows about files, without the page (docs/files.md).
import type { FileEntry } from './core.js';

export type FileKind = 'folder' | 'image' | 'pdf' | 'doc' | 'text' | 'code' | 'office' | 'sheet' | 'audio' | 'video' | 'archive' | 'other';

const KINDS: Partial<Record<FileKind, string>> = {
	image: 'png jpg jpeg gif webp bmp ico svg',
	pdf: 'pdf',
	doc: 'md markdown',
	office: 'docx docm odt pptx pptm odp',
	text: 'txt log rtf org tex',
	code: 'js ts jsx tsx svelte rs py rb go c h cpp hpp java kt swift sh bash zsh fish css scss html xml json toml yaml yml ini conf sql lua php',
	sheet: 'csv tsv xlsx xls ods',
	audio: 'mp3 ogg oga flac wav m4a aac opus',
	video: 'mp4 mkv webm mov avi m4v',
	archive: 'zip tar gz tgz xz bz2 zst 7z rar'
};
const BY_EXT = new Map<string, FileKind>(
	Object.entries(KINDS).flatMap(([kind, exts]) => exts.split(' ').map((e) => [e, kind as FileKind] as const))
);

export const extension = (name: string) => (/^.+\.([^.]+)$/.exec(name)?.[1] ?? '').toLowerCase();
/** What the catalogue knows of a file is its path: no extension, a folder. */
export function entryOf(path: string): { name: string; dir: boolean; path: string } {
	const name = path.split('/').pop() ?? path;
	return { name, dir: !/.\.[^.\s]+$/.test(name), path };
}

export const kindOf = (e: { name: string; dir: boolean }): FileKind =>
	e.dir ? 'folder' : (BY_EXT.get(extension(e.name)) ?? 'other');

const NAMES: Record<FileKind, string> = {
	folder: 'Folder',
	image: 'Picture',
	pdf: 'PDF',
	doc: 'Document',
	office: 'Document',
	text: 'Text',
	code: 'Code',
	sheet: 'Table',
	audio: 'Audio',
	video: 'Video',
	archive: 'Archive',
	other: 'File'
};
export function kindName(e: { name: string; dir: boolean }): string {
	const kind = kindOf(e);
	const ext = extension(e.name).toUpperCase();
	return kind === 'folder' || kind === 'pdf' || !ext ? NAMES[kind] : `${NAMES[kind]} · ${ext}`;
}

export function sizeText(bytes: number): string {
	if (bytes < 1000) return `${bytes} B`;
	const units = ['kB', 'MB', 'GB', 'TB'];
	let n = bytes / 1000;
	let i = 0;
	while (n >= 999.5 && i < units.length - 1) {
		n /= 1000;
		i++;
	}
	return `${n < 10 ? n.toFixed(1) : Math.round(n)} ${units[i]}`;
}

/** "14:36", "Yesterday, 14:36", "3 Dec", "3 Dec 2024". */
export function dateText(ms: number, now: Date): string {
	const d = new Date(ms);
	const day = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
	const gap = Math.round((day(now) - day(d)) / 86_400_000);
	const hour = d.toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit' });
	if (gap === 0) return `Today, ${hour}`;
	if (gap === 1) return `Yesterday, ${hour}`;
	return d.toLocaleDateString('en-GB', {
		day: 'numeric',
		month: 'short',
		...(d.getFullYear() === now.getFullYear() ? {} : { year: 'numeric' })
	});
}

export const nameOf = (path: string) => (path === '~' ? 'Home folder' : path === 'recent' ? 'Recent' : (path.split('/').pop() ?? path));
export const parentOf = (path: string) => (path.includes('/') ? path.slice(0, path.lastIndexOf('/')) : null);
/** The folders from home to `dir`, itself included. */
export function trail(dir: string): { path: string; name: string }[] {
	const parts = dir.split('/');
	return parts.map((_, i) => {
		const path = parts.slice(0, i + 1).join('/');
		return { path, name: nameOf(path) };
	});
}

export type SortKey = 'name' | 'date' | 'size' | 'kind';
export interface Sort {
	by: SortKey;
	/** Reversed from what is natural: A to Z, the latest, the largest first. */
	back: boolean;
}

const byName = new Intl.Collator('en', { numeric: true, sensitivity: 'base' });
export function sorted(entries: FileEntry[], sort: Sort): FileEntry[] {
	const way = sort.back ? -1 : 1;
	const compare: Record<SortKey, (a: FileEntry, b: FileEntry) => number> = {
		name: () => 0,
		date: (a, b) => b.modified_ms - a.modified_ms,
		size: (a, b) => (a.dir ? 0 : b.size - a.size),
		kind: (a, b) => byName.compare(kindName(a), kindName(b))
	};
	return [...entries].sort(
		(a, b) => Number(b.dir) - Number(a.dir) || way * (compare[sort.by](a, b) || byName.compare(a.name, b.name))
	);
}

const plain = (s: string) =>
	s
		.normalize('NFD')
		.replace(/[̀-ͯ]/g, '')
		.toLowerCase();
export const matches = (name: string, filter: string) => plain(name).includes(plain(filter.trim()));

/** The address of a file the page draws; `thumb`: a small picture. */
export function fileUrl(e: { path: string; modified_ms: number }, thumb?: number): string {
	const path = e.path.split('/').map(encodeURIComponent).join('/');
	// The date makes it a new picture once the file changed.
	return `hubio://file/${path}?v=${e.modified_ms}${thumb ? `&thumb=${thumb}` : ''}`;
}

/** The app that opens this file better than a preview, if there is one. */
export function appFor(path: string): string | null {
	if (/^~\/Documents\/Docs\/[^/]+\.md$/i.test(path)) return 'org.hubio.docs';
	if (/^~\/Documents\/Tables\/.+\.(xlsx|csv)$/i.test(path)) return 'org.hubio.tables';
	return null;
}

/** What to select in a name being changed: all but the extension. */
export function stemEnd(name: string, dir: boolean): number {
	const dot = name.lastIndexOf('.');
	return dir || dot <= 0 ? name.length : dot;
}

export const howMany = (n: number, one = 'item') => `${n} ${one}${n === 1 ? '' : 's'}`;

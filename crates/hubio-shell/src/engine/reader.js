// Reading mode: run in the page by the shell (engine/servo.rs). It finds the
// article of the page, writes it again with nothing around, and puts the page
// back as it was when asked again. The page itself is only hidden: it goes on
// and nothing of it is lost. Finding words, selecting and the zoom work as on
// any page. Nothing is fetched: the text is the one already on screen, so an
// article one had to sign in for can be read too.
(want) => {
  const KEY = '__hubioReaderState';
  const answer = (o) => JSON.stringify(o);
  const html = document.documentElement;

  const state = window[KEY];
  if (state) {
    if (want === 'on') return answer({ on: true, minutes: state.minutes });
    state.leave();
    return answer({ on: false });
  }
  if (want === 'off' || !document.body) return answer({ on: false });

  const words = (e) => (e.textContent || '').replace(/\s+/g, ' ').trim();
  const NEVER = new Set(
    'SCRIPT STYLE NOSCRIPT TEMPLATE NAV ASIDE FOOTER FORM BUTTON INPUT SELECT TEXTAREA IFRAME OBJECT EMBED SVG CANVAS VIDEO AUDIO DIALOG MENU'.split(' ')
  );
  const AROUND =
    /(^|[\s_-])(share|sharing|social|related|recommend\w*|newsletter|promo\w*|comments?|disqus|breadcrumbs?|sidebar|advert\w*|ads?|cookies?|banner|subscribe|sponsor\w*|toolbar|pagination|navbox|menu|outbrain|taboola|editsection|infobox|toc)([\s_-]|$)/i;
  const ROLES = new Set(['navigation', 'complementary', 'banner', 'contentinfo', 'search', 'dialog', 'menu', 'toolbar', 'button']);
  /** How much of its text is links. */
  const linked = (e) => {
    const all = words(e).length || 1;
    let links = 0;
    for (const a of e.querySelectorAll('a')) links += words(a).length;
    return links / all;
  };
  const around = (e) => {
    const name = `${typeof e.className === 'string' ? e.className : ''} ${e.id || ''}`;
    return AROUND.test(name);
  };
  const left = (e) => {
    if (NEVER.has(e.tagName.toUpperCase()) || ROLES.has(e.getAttribute('role'))) return true;
    if (e.getAttribute('aria-hidden') === 'true' && !e.querySelector('img')) return true;
    // A name can lie: what holds most of a text is the article all the same.
    if (around(e) && (words(e).length < 1200 || linked(e) > 0.4)) return true;
    return getComputedStyle(e).display === 'none';
  };

  // ---- Where the article is: the block whose paragraphs say the most.
  const scores = new Map();
  const give = (e, n) => e && e !== html && scores.set(e, (scores.get(e) || 0) + n);
  const pieces = Array.from(document.body.querySelectorAll('p, pre, blockquote > div, td, section > div')).slice(0, 4000);
  for (const p of pieces) {
    const text = words(p);
    if (text.length < 40 || (p.tagName !== 'P' && p.querySelector('p, div'))) continue;
    if (p.closest('nav, aside, footer, form, dialog, [role=navigation], [role=complementary], [role=dialog]')) continue;
    const n = (1 + Math.min(text.length / 100, 4) + (text.match(/[,;、，]/g) || []).length * 0.4) * (1 - Math.min(linked(p), 1));
    give(p.parentElement, n);
    give(p.parentElement?.parentElement, n / 2);
    give(p.parentElement?.parentElement?.parentElement, n / 4);
  }
  let best = null;
  let most = 0;
  for (const [e, n] of scores) {
    const s = n * (1 - Math.min(linked(e), 1)) * (around(e) ? 0.5 : 1);
    if (s > most) [best, most] = [e, s];
  }
  if (best) {
    const article = best.closest('article, [itemprop=articleBody]');
    if (article && linked(article) < 0.5) best = article;
    // Written in sections: what is around them all.
    for (let up = best.parentElement; up && up !== document.body && up !== html; up = up.parentElement) {
      let sides = 0;
      for (const c of up.children) if (c !== best && (scores.get(c) || 0) > most * 0.25) sides++;
      if (!sides) break;
      best = up;
    }
  }

  // ---- The same, written again: only these elements, and none of the
  // page's own classes, styles or handlers.
  const dark = matchMedia('(prefers-color-scheme: dark)').matches;
  const ink = dark
    ? { back: '#0f1015', text: '#dfe0e6', strong: '#f4f4f7', quiet: '#9a9dab', line: '#2b2d38', link: '#a7adff', box: '#181a22' }
    : { back: '#fbfaf7', text: '#2a2b31', strong: '#111216', quiet: '#6a6d7a', line: '#dedcd5', link: '#4a4fc4', box: '#f1efe9' };
  const serif = 'Charter, "Bitstream Charter", Georgia, "Noto Serif", "Liberation Serif", serif';
  const sans = 'Inter, "Noto Sans", "Liberation Sans", system-ui, sans-serif';
  const LOOK = {
    P: 'margin:0 0 1.25em',
    H2: `margin:2em 0 .6em;font:600 1.4em/1.3 ${sans};color:${ink.strong}`,
    H3: `margin:1.7em 0 .5em;font:600 1.15em/1.35 ${sans};color:${ink.strong}`,
    H4: `margin:1.5em 0 .4em;font:600 1em/1.4 ${sans};color:${ink.strong}`,
    UL: 'margin:0 0 1.25em;padding:0 0 0 1.4em;list-style:disc outside',
    OL: 'margin:0 0 1.25em;padding:0 0 0 1.6em;list-style:decimal outside',
    LI: 'display:list-item;margin:0 0 .45em',
    DL: 'margin:0 0 1.25em',
    DT: 'font-weight:600;margin:0',
    DD: 'margin:0 0 .6em 1.4em',
    BLOCKQUOTE: `margin:1.5em 0;padding:0 0 0 1.1em;border-left:3px solid ${ink.line};color:${ink.quiet};font-style:italic`,
    PRE: `margin:0 0 1.4em;padding:.9em 1em;overflow-x:auto;white-space:pre;border-radius:8px;background:${ink.box};font:.8em/1.55 "Liberation Mono",monospace`,
    CODE: `padding:.1em .3em;border-radius:4px;background:${ink.box};font:.86em/1.4 "Liberation Mono",monospace`,
    FIGURE: 'margin:1.8em 0',
    FIGCAPTION: `margin:.6em 0 0;font:.76em/1.5 ${sans};color:${ink.quiet}`,
    IMG: 'display:block;max-width:100%;height:auto;margin:0 auto;border-radius:8px',
    TABLE: `margin:0 0 1.5em;border-collapse:collapse;font:.82em/1.5 ${sans}`,
    TH: `padding:.45em .7em;border-bottom:1px solid ${ink.quiet};text-align:left;font-weight:600`,
    TD: `padding:.45em .7em;border-bottom:1px solid ${ink.line};text-align:left;vertical-align:top`,
    HR: `margin:2.2em auto;width:30%;border:0;border-top:1px solid ${ink.line}`,
    A: `color:${ink.link};text-decoration:underline;text-underline-offset:.15em`,
    STRONG: `font-weight:700;color:${ink.strong}`,
    EM: 'font-style:italic',
    MARK: `background:${ink.box};color:inherit`,
    SUB: 'font-size:.72em;vertical-align:sub',
    SUP: 'font-size:.72em;vertical-align:super',
    BR: '', SMALL: '', DEL: '', INS: '', CITE: 'font-style:italic', Q: '', KBD: '', ABBR: '', THEAD: '', TBODY: '', TR: ''
  };
  const AS = { H1: 'H2', H5: 'H4', H6: 'H4', B: 'STRONG', I: 'EM', SAMP: 'CODE', TT: 'CODE', S: 'DEL' };
  const INLINE = new Set('A STRONG EM CODE SMALL MARK SUB SUP BR DEL INS CITE Q KBD ABBR'.split(' '));
  const make = (tag, look = LOOK[tag] || '') => {
    const e = document.createElement(tag);
    if (look) e.style.cssText = look;
    return e;
  };

  let pictures = 0;
  const picture = (img) => {
    // Not there yet when the page waits for the scroll.
    const lazy = img.getAttribute('data-src') || img.getAttribute('data-original') || img.getAttribute('data-lazy-src');
    const source = img.currentSrc && !/^data:/.test(img.currentSrc) ? img.currentSrc : lazy || img.getAttribute('src');
    if (!source || pictures >= 60) return null;
    const wide = img.naturalWidth || Number(img.getAttribute('width')) || 0;
    // A face, an icon: small on the page, whatever the file's own size.
    const shown = img.getBoundingClientRect().width;
    if ((wide && wide < 120) || (shown > 0 && shown < 100)) return null;
    let url;
    try {
      url = new URL(source, document.baseURI);
    } catch {
      return null;
    }
    if (!/^(https?|data|blob):$/.test(url.protocol)) return null;
    pictures++;
    const e = make('IMG');
    e.src = url.href;
    e.alt = img.alt || '';
    return e;
  };

  let count = 0;
  /** Puts what `from` holds in `to`; loose text goes in paragraphs. */
  const write = (from, to, loose) => {
    let line = null;
    const inlineIn = () => (loose ? (line ??= to.appendChild(make('P'))) : to);
    for (const n of from.childNodes) {
      if (++count > 60000) return;
      if (n.nodeType === 3) {
        if (n.data.trim() || (!loose && n.data) || line) inlineIn().append(n.data);
        continue;
      }
      if (n.nodeType !== 1 || left(n)) continue;
      const tag = n.tagName.toUpperCase();
      if (tag === 'IMG') {
        const img = picture(n);
        if (img) to.append(img);
        line = null;
        continue;
      }
      const as = AS[tag] || tag;
      if (!(as in LOOK)) {
        // Something to lay out only, or unknown: what it holds stays.
        const inline = getComputedStyle(n).display.startsWith('inline');
        if (inline && !n.querySelector('p, div, figure, img, ul, ol, h2, h3')) write(n, inlineIn(), false);
        else {
          line = null;
          write(n, to, loose);
        }
        continue;
      }
      if (INLINE.has(as)) {
        if (as === 'A' && n.querySelector('p, div, figure, h2, h3, img')) {
          write(n, to, loose);
          continue;
        }
        const e = make(as);
        if (as === 'A') {
          if (/^https?:$/.test(n.protocol)) e.href = n.href;
          else e.style.cssText = '';
        }
        // Code in a block has the look of the block.
        if (as === 'CODE' && to.tagName === 'PRE') e.style.cssText = 'font:inherit';
        write(n, e, false);
        if (as === 'BR' || e.childNodes.length) inlineIn().append(e);
        continue;
      }
      line = null;
      // A heading that is only a link to elsewhere, an empty block.
      if (as !== 'HR' && !words(n) && !n.querySelector('img')) continue;
      const e = make(as);
      write(n, e, as === 'BLOCKQUOTE' || as === 'FIGURE');
      if (as === 'HR' || e.childNodes.length) to.append(e);
    }
  };

  const meta = (...names) => {
    for (const name of names) {
      const e = document.querySelector(`meta[property="${name}"], meta[name="${name}"]`);
      const text = e?.content?.replace(/\s+/g, ' ').trim();
      if (text) return text;
    }
    return '';
  };

  const text = make('DIV');
  if (best) write(best, text, true);
  const length = words(text).length;
  if (length < 500) return answer({ on: false, none: true });

  // ---- Its head
  const headings = Array.from(document.querySelectorAll('h1')).filter((h) => words(h));
  let title = headings.length === 1 ? words(headings[0]) : meta('og:title', 'twitter:title') || (headings[0] ? words(headings[0]) : '');
  title = (title || document.title || '').slice(0, 300);
  // Said once.
  const same = (a, b) => a.toLowerCase().replace(/\W+/g, '') === b.toLowerCase().replace(/\W+/g, '');
  const firstHeading = text.querySelector('h2');
  if (firstHeading && same(words(firstHeading), title)) firstHeading.remove();
  const minutes = Math.max(1, Math.round((words(text).split(' ').length || length / 5) / 230));
  let by = meta('author', 'article:author', 'parsely-author');
  if (!by || /^https?:/.test(by)) by = words(document.querySelector('[rel=author], [itemprop=author], .byline') || make('P'));
  by = by.replace(/^(by|par)\s+/i, '').slice(0, 120);
  const dated = meta('article:published_time', 'date', 'dc.date') || document.querySelector('time[datetime]')?.getAttribute('datetime') || '';
  const day = dated && !isNaN(new Date(dated)) ? new Date(dated).toLocaleDateString('en-GB', { day: 'numeric', month: 'long', year: 'numeric' }) : '';

  const page = make(
    'DIV',
    `box-sizing:border-box;max-width:42rem;margin:0 auto;padding:4rem 1.5rem 8rem;font:400 19px/1.65 ${serif};color:${ink.text};text-align:left;overflow-wrap:break-word`
  );
  const head = make('DIV', `margin:0 0 2.4em;padding:0 0 1.5em;border-bottom:1px solid ${ink.line}`);
  const line = (what, look) => {
    if (!what) return;
    const e = make('DIV', look);
    e.textContent = what;
    head.append(e);
  };
  line(location.hostname.replace(/^www\./, ''), `font:500 .72em/1.4 ${sans};color:${ink.quiet}`);
  line(title, `margin:.5em 0 .5em;font:700 1.85em/1.22 ${sans};letter-spacing:-.015em;color:${ink.strong}`);
  line([by, day, `${minutes} min`].filter(Boolean).join('  ·  '), `font:400 .74em/1.5 ${sans};color:${ink.quiet}`);
  page.append(head, text);

  // ---- In place of the page
  const was = { html: html.getAttribute('style'), body: document.body.getAttribute('style'), body_: document.body, x: scrollX, y: scrollY };
  const sheets = Array.from(document.styleSheets).filter((s) => !s.disabled);
  const adopted = document.adoptedStyleSheets ? Array.from(document.adoptedStyleSheets) : [];
  for (const s of sheets) s.disabled = true;
  if (adopted.length) document.adoptedStyleSheets = [];
  html.setAttribute('style', '');
  html.style.cssText = `background:${ink.back};color-scheme:${dark ? 'dark' : 'light'};overflow:auto;height:auto;margin:0;padding:0`;
  was.body_.style.setProperty('display', 'none', 'important');
  html.append(page);
  window.scrollTo(0, 0);
  const put = (e, style) => (style === null ? e.removeAttribute('style') : e.setAttribute('style', style));
  Object.defineProperty(window, KEY, {
    configurable: true,
    enumerable: false,
    value: {
      minutes,
      leave: () => {
        page.remove();
        for (const s of sheets) s.disabled = false;
        if (adopted.length) document.adoptedStyleSheets = adopted;
        put(html, was.html);
        put(was.body_, was.body);
        delete window[KEY];
        window.scrollTo(was.x, was.y);
      }
    }
  });
  return answer({ on: true, minutes });
}

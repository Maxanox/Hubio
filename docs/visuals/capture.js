// Turns each HTML illustration of this folder into a WebP in docs/img/readme/.
// (PNG is several times heavier.)
//
//   node docs/visuals/capture.js            # all of them
//   node docs/visuals/capture.js hero       # just one
//
// Needs Playwright with Chromium (npm i playwright && npx playwright install chromium).
const path = require('path');
const fs = require('fs');
const { chromium } = require('playwright');

const dir = __dirname;
const out = path.join(dir, '..', 'img', 'readme');

(async () => {
  fs.mkdirSync(out, { recursive: true });
  const wanted = process.argv.slice(2);
  const names = fs.readdirSync(dir)
    .filter((f) => f.endsWith('.html'))
    .map((f) => f.replace(/\.html$/, ''))
    .filter((n) => wanted.length === 0 || wanted.includes(n));

  const browser = await chromium.launch();
  const page = await browser.newPage({ viewport: { width: 1300, height: 900 }, deviceScaleFactor: 2 });
  for (const name of names) {
    await page.goto('file://' + path.join(dir, name + '.html'));
    await page.evaluate(() => document.fonts.ready);
    const png = await page.locator('.card').screenshot({ omitBackground: true });
    // Chromium itself converts the PNG to WebP through a canvas: no extra dependency.
    const b64 = await page.evaluate(async (data) => {
      const img = new Image();
      img.src = 'data:image/png;base64,' + data;
      await img.decode();
      const c = document.createElement('canvas');
      c.width = img.width;
      c.height = img.height;
      c.getContext('2d').drawImage(img, 0, 0);
      return c.toDataURL('image/webp', 0.9).split(',')[1];
    }, png.toString('base64'));
    const file = path.join(out, name + '.webp');
    fs.writeFileSync(file, Buffer.from(b64, 'base64'));
    console.log('wrote', path.relative(process.cwd(), file));
  }
  await browser.close();
})();

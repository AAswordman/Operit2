import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import { test } from 'node:test';

const require = createRequire(new URL('../../plugins/packages/external/openui/package.json', import.meta.url));
const { chromium } = require('playwright');
const assets = new URL('../../plugins/packages/buildin/html_cards/resources/', import.meta.url);

test('inline HTML cards render legacy components, resize and isolate message scripts', async () => {
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({ viewport: { width: 360, height: 400 } });
    const origin = 'https://html-cards.operit.local/';
    await page.route(origin + '**', route => {
      const name = route.request().url() === origin ? 'index.html' : 'material_symbols_rounded_static.woff2';
      return route.fulfill({ path: fileURLToPath(new URL(name, assets)) });
    });
    await page.goto(origin);
    await page.evaluate(() => {
      window.CardSize = { resize(h) { window.measured = h; } };
      window.renderCard('<html class="status-card" color="#FF2D55"><metric label="Mood" value="开心" icon="favorite"/><metric label="Energy" value="120%"/><badge type="success">OK</badge><progress label="Power" value="125"/></html>', '#202124');
    });
    await page.waitForFunction(() => window.measured > 40);
    assert.deepEqual(await page.locator('metric b').allTextContents(), ['开心', '120%']);
    assert.equal(await page.locator('.card-progress').textContent(), 'Power 100%');
    assert.equal(await page.locator('badge').textContent(), 'OK');
    await page.evaluate(() => document.fonts.ready);
    assert.ok(await page.evaluate(() => document.fonts.check('20px Symbols')));
    assert.ok((await page.locator('.material-symbols-rounded').first().boundingBox()).width < 25);
    await page.evaluate(() => window.renderCard('<html><style>p{height:140px}</style><p>updated</p><script>window.ran=true</script><img src="x" onerror="window.ran=true"></html>'));
    await page.waitForFunction(() => window.measured >= 140);
    assert.equal(await page.locator('metric').count(), 0);
    assert.equal(await page.evaluate(() => window.ran), undefined);
  } finally {
    await browser.close();
  }
});

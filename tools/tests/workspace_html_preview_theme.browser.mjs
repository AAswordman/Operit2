import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { test } from 'node:test';

const require = createRequire(new URL('../../plugins/packages/external/openui/package.json', import.meta.url));
const { chromium } = require('playwright');
const source = readFileSync(new URL('../../apps/flutter/app/assets/webview/darkreader.js', import.meta.url), 'utf8');

/** Verifies native color scheme changes in an opaque-origin HTML preview. */
test('HTML report colors follow added dark mode and return to their original values', async () => {
  const browser = await chromium.launch({ headless: true });
  try {
    // Let the iframe's CSS preference drive its native media query.
    const page = await browser.newPage({ colorScheme: null });
    const html = `<!doctype html><html><head><style>
      html { background: #fff; }
      body { color: #19324b; }
      th { background: #edf2f6; }
      </style><script>${source}\nDarkReader.auto({});</script></head>
      <body><p>Report</p><table><tr><th>Heading</th></tr></table></body></html>`;
    const url = `data:text/html;base64,${Buffer.from(html).toString('base64')}`;
    await page.setContent(`<iframe style="color-scheme:light" src="${url}"></iframe>`);
    const iframe = page.locator('iframe');
    const frame = await (await iframe.elementHandle()).contentFrame();

    /** Reads the visible colors of the report without crossing its origin in page code. */
    const colors = () => frame.evaluate(() => ({
      text: getComputedStyle(document.querySelector('p')).color,
      background: getComputedStyle(document.documentElement).backgroundColor,
      heading: getComputedStyle(document.querySelector('th')).backgroundColor,
    }));
    await frame.waitForSelector('th');
    const element = await frame.locator('p').elementHandle();
    const light = await colors();
    assert.deepEqual(light, {
      text: 'rgb(25, 50, 75)',
      background: 'rgb(255, 255, 255)',
      heading: 'rgb(237, 242, 246)',
    });

    await iframe.evaluate(frame => { frame.style.colorScheme = 'dark'; });
    await frame.waitForFunction(() => getComputedStyle(document.querySelector('th')).backgroundColor !== 'rgb(237, 242, 246)');
    const dark = await colors();
    assert.deepEqual(dark, {
      text: 'rgb(200, 196, 189)',
      background: 'rgb(24, 26, 27)',
      heading: 'rgb(32, 34, 36)',
    });

    await iframe.evaluate(frame => { frame.style.colorScheme = 'light'; });
    await frame.waitForFunction(() => getComputedStyle(document.querySelector('th')).backgroundColor === 'rgb(237, 242, 246)');
    assert.deepEqual(await colors(), light);
    assert.equal(await element.evaluate(node => node === document.querySelector('p')), true);
  } finally {
    await browser.close();
  }
});

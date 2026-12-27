// Spike S1b: load one matrix page in one Playwright browser and require
// non-zero bytes. Usage: node check.mjs ENGINE URL (chromium|firefox|webkit).
// Prints "OK <engine> <url> bytes=N"; any failure throws.
import { chromium, firefox, webkit } from 'playwright';

const engines = { chromium, firefox, webkit };
const [engine, url] = process.argv.slice(2);
if (!engines[engine] || !url) throw new Error('usage: node check.mjs ENGINE URL');

const browser = await engines[engine].launch({ executablePath: process.env[engine.toUpperCase() + '_PATH'], timeout: 15000 });
try {
	const page = await browser.newPage();
	page.on('pageerror', error => { throw error; });
	await page.goto(url);
	await page.waitForFunction(() => document.body.innerText !== 'Running', null, { timeout: 30000 });
	const text = await page.locator('body').innerText();
	const n = Number(text);
	if (!Number.isInteger(n) || n <= 0) throw new Error('no bytes: ' + text);
	console.log(`OK ${engine} ${url} ${browser.version()} bytes=${n}`);
} finally {
	await browser.close();
}

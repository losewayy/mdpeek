// npm install --no-save playwright-core; CHROMIUM=/path/to/chrome node tests/renderer-bench.cjs [baseline-assets-dir]
// Uses trusted, fixed fixtures and intercepts all requests; no external services.
const { chromium } = require('playwright-core');
const { readFileSync, statSync } = require('node:fs');
const { resolve, basename } = require('node:path');
const assert = require('node:assert/strict');
const current = resolve(__dirname, '../assets');
const baseline = process.argv[2] && resolve(process.argv[2]);
const prose = Array.from({length: 240}, (_, i) => '## Section ' + i + '\n\n' +
  'A short paragraph for the renderer benchmark. '.repeat(24)).join('\n\n');
const origin = 'http://mdpeek.localhost';
const doc = async (page, text, dir='/home/reader') => {
  await page.evaluate(([b64, dir]) => render(b64, 'fixture.md', dir),
    [Buffer.from(text).toString('base64'), dir]);
};
async function open(browser, assets) {
  const context = await browser.newContext({viewport:{width:1024,height:768}});
  const page = await context.newPage(), requested = [];
  await page.route('**/*', async route => {
    const url = new URL(route.request().url());
    if (url.origin !== origin) return route.abort();
    const name = url.pathname === '/' ? 'index.html' : basename(url.pathname);
    if (!['index.html','marked.min.js','mermaid.min.js','highlight.min.js'].includes(name))
      return route.fulfill({status:404, body:''});
    requested.push(name);
    await route.fulfill({body:readFileSync(resolve(assets, name)), contentType:
      name.endsWith('html') ? 'text/html; charset=utf-8' : 'application/javascript'});
  });
  await page.goto(origin);
  return {context, page, requested};
}
async function correctness(browser) {
  const {context, page, requested} = await open(browser, current);
  await doc(page, '# Plain\n\nNo expensive features.');
  assert.deepEqual(requested.filter(x=>x.endsWith('.js')), ['marked.min.js']);
  for (const [dir, image, expected] of [
    ['/home/read #/docs', '../pic%20%25.png', '/home/read #/pic %.png'],
    ['C:\\read #\\docs', '../pic%20%25.png', 'C:/read #/pic %.png'],
    ['\\\\server\\share\\read #\\docs', 'pic%20%25.png', '\\\\server\\share\\read #\\docs\\pic %.png'],
    ['\\\\localhost\\share\\笔记', '图片.png', '\\\\localhost\\share\\笔记\\图片.png'],
  ]) {
    await doc(page, '![a](' + image + ')', dir);
    const url = new URL(await page.locator('article img').getAttribute('src'), origin);
    assert.equal(url.pathname,'/__file');
    assert.equal(url.searchParams.get('p'),expected);
  }
  await doc(page, '~~~js\nconst answer = 42;\n~~~');
  await page.locator('pre code.hljs span').first().waitFor();
  assert(!requested.includes('mermaid.min.js'));
  await doc(page,'~~~mermaid\ngraph LR\n A-->B\n~~~');
  await page.locator('.mermaid svg').waitFor();
  await page.evaluate(()=>toggleTheme());
  await page.locator('.mermaid svg').waitFor();
  assert.equal(requested.filter(x=>x==='mermaid.min.js').length,1);
  await doc(page, prose);
  await page.evaluate(()=>toggleToc());
  assert.equal(await page.locator('#toc-items a.active').count(),1);
  await page.evaluate(()=>{scrollTo(0,document.body.scrollHeight);updateTocActive()});
  assert.notEqual(await page.locator('#toc-items .active').textContent(),'Section 0');
  await page.evaluate(()=>toggleSource());
  assert(await page.locator('pre.src').isVisible());
  assert.equal(await page.locator('#toc-items a').count(),0);
  await context.close();
}
async function sample(browser, assets) {
  const {context, page, requested} = await open(browser, assets);
  await doc(page,prose);
  const marks = await page.evaluate(async () => {
    await new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
    const first = performance.now();
    // Isolate the two synchronous handlers from RAF scheduling and actual scrolling.
    const start = performance.now();
    for(let i=0;i<50;i++){updateStatus();updateTocActive()}
    return {readyMs:first, idleScroll50Ms:performance.now()-start};
  });
  const occupied = requested.filter(x=>x.endsWith('.js')).reduce((n,x)=>n+statSync(resolve(assets,x)).size,0);
  const cdp = await context.newCDPSession(page);
  await cdp.send('HeapProfiler.collectGarbage');
  const {usedSize}=await cdp.send('Runtime.getHeapUsage');
  await context.close();
  return {...marks, requestedScriptBytes:occupied, usedJsHeap:usedSize};
}
(async () => {
  const browser=await chromium.launch({executablePath:process.env.CHROMIUM,headless:true});
  try {
    await correctness(browser);
    console.log('Renderer regression checks passed. Chromium',browser.version());
    const runs={current:[],base:[]};
    // Throw away first run per variant, alternate order to reduce warmup bias.
    const dirs=baseline ? [['current',current],['base',baseline]] : [['current',current]];
    for(const [_,dir] of dirs) await sample(browser,dir);
    for(let i=0;i<7;i++)
      for(const [label,dir] of (i%2 ? dirs.slice().reverse() : dirs)) runs[label].push(await sample(browser,dir));
    for(const [label] of dirs) {
      const median = k=>runs[label].map(x=>x[k]).sort((a,b)=>a-b)[3];
      console.log(label,'7 fresh-context medians; 240 headings;',Object.fromEntries(Object.keys(runs[label][0]).map(k=>[k,median(k)])));
    }
  } finally {await browser.close()}
})().catch(err=>{console.error(err);process.exitCode=1});

import { chromium, firefox } from 'playwright';
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { readFile, mkdir } from 'node:fs/promises';
import { load } from './helpers.mjs';
const html=await readFile('resources/studio.html');
const server=createServer((req,res)=>{res.writeHead(200,{'Content-Type':'text/html;charset=utf-8'});res.end(html);});
await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));
const url=`http://127.0.0.1:${server.address().port}/?test=1`;
const {encodeWav}=await load('web/audio/wav.ts');
const tone=Float32Array.from({length:44100},(_,i)=>.5*Math.sin(2*Math.PI*440*i/44100));
const file=process.env.SAMPLER_WAV || {name:'test.wav',mimeType:'audio/wav',buffer:Buffer.from(encodeWav([tone,tone],44100))};
const browser=process.env.MUSIC_STUDIO_BROWSER==='firefox' ? await firefox.launch() : await chromium.launch({channel:'chrome',headless:true});
try {
 await mkdir('.test-output',{recursive:true});
 for(const width of [390,1440]){
  const page=await browser.newPage({viewport:{width,height:844}});
  const errors=[];page.on('pageerror',e=>errors.push(String(e)));
  page.setDefaultTimeout(16000);
  const click=action=>page.locator('[data-action="'+action+'"]').first().click();
  try {
   await page.goto(url);await page.waitForFunction(()=>window.__musicTest);
   await click('project-menu');await click('new');
   await page.waitForFunction(()=>!window.__musicTest.project().tracks.length);
   await click('library');
   const chooser=page.waitForEvent('filechooser');await click('new-sample');
   await (await chooser).setFiles(file);
   await page.locator('#clip-root').selectOption('69');
   await page.locator('#clip-length').fill('19200');
   await page.locator('#clip-place').check();
   await page.locator('#clip-listen').click();
   await page.screenshot({path:`.test-output/clip-${width}.png`});
   await page.locator('.sample-dialog [value="save"]').click();
   await page.waitForFunction(()=>window.__musicTest.project().tracks[0]?.sample?.frames===19200);
   await page.locator('[data-sample=mode]').selectOption('loop');
   await page.waitForFunction(()=>window.__musicTest.project().tracks[0].sample.mode==='loop');
   await page.locator('#sampletranspose').focus();await page.keyboard.press('ArrowUp');
   await page.waitForFunction(()=>window.__musicTest.project().tracks[0].sample.transpose===1);
   await page.screenshot({path:`.test-output/sampler-${width}.png`});
   await page.keyboard.press('Tab');
   if(process.env.MUSIC_STUDIO_SKIP_LIVE!=='1') {
     const key=page.locator('[data-preview-pitch="69"]');
     const rect=await key.boundingBox();await page.mouse.move(rect.x+rect.width/2,rect.y+rect.height*.85);await page.mouse.down();
     await page.waitForFunction(()=>window.__musicTest.audition().enginePitches.includes(69)&&window.__musicTest.state().peak>.001);
     await page.mouse.up();
   }
   const note=await page.evaluate(()=>window.__musicTest.project().tracks[0].notes[0]);
   assert.equal(note.pitch,69);
   assert.equal(note.start,0);
   assert.ok(Math.abs(note.duration-.8*112/60)<1e-5);
   await page.reload();await page.waitForFunction(()=>window.__musicTest?.project().tracks[0]?.notes.length===1);
   if(process.env.MUSIC_STUDIO_SKIP_LIVE!=='1') {
     await click('play');
     await page.waitForFunction(()=>window.__musicTest.state().peak>.001);
     await click('stop');
   } else console.warn('SKIP live AudioWorklet');
   const result=await page.evaluate(()=>window.__musicTest.render());
   assert.ok(result.peak>.01);assert.equal(result.dropped,0);
   await click('project-menu');
   await page.locator('[data-template="operit-coda"]').click();
   await page.waitForFunction(()=>window.__musicTest.project().tracks.length===9);
   if(process.env.MUSIC_STUDIO_SKIP_LIVE!=='1'){
     await click('play');
     await page.waitForFunction(()=>window.__musicTest.state().peak>.001 && window.__musicTest.state().dsp.trackPeaks?.[0]>0);
     await click('stop');
   }
   assert.deepEqual(errors,[]);
   console.log('PASS sampled audio import, tune, reload & WAV',width,result.peak);
  } catch(e) {
   console.error(await page.evaluate(()=>window.__musicTest?.state()),errors,await page.locator('.notice').allTextContents());
   await page.screenshot({path:'.test-output/sampler-failure.png'});throw e;
  } finally {await page.close();}
 }
} finally {await browser.close();server.close();}

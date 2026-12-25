import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import test from 'node:test';

const source = readFileSync(new URL('../../apps/flutter/app/web/runtime/src/operit_data_rescue_worker.ts', import.meta.url), 'utf8');

/** Extracts the production worker functions while retaining their real chunk loops. */
function implementation(start, end, dependencies, result) {
  const first = source.indexOf(start);
  const last = source.indexOf(end, first);
  assert.ok(first >= 0 && last > first);
  const code = stripTypeScriptTypes(source.slice(first, last), { mode: 'transform' });
  return new Function(...Object.keys(dependencies), `${code}; return ${result};`)(...Object.values(dependencies));
}

/** Runs the actual publication loop with virtual packed files. */
function publication(size, truncated = false) {
  const compaction = readFileSync(new URL('../../apps/flutter/app/web/runtime/src/runtime_storage_compaction.ts', import.meta.url), 'utf8');
  const copy = compaction.slice(compaction.indexOf('function copyStorageRange('), compaction.indexOf('export class RuntimeStorageCompaction'));
  const copyStorageRange = new Function(stripTypeScriptTypes(copy, {mode:'transform'}) + ';return copyStorageRange;')();
  const state = {offset:0, progress:0, closed:false, flushed:false, published:false};
  const output = {
    write(bytes, {at}) { assert.equal(at, state.offset); state.offset += bytes.length; return bytes.length; },
    flush() { state.flushed = true; }, close() { state.closed = true; },
  };
  const dir = {getFileHandle:async () => ({createSyncAccessHandle:async () => output})};
  const publish = implementation('async function publish(', 'const packageRecordPath', {
    copyStorageRange, readSecrets: () => ({}), identityDirectory: async id => { assert.equal(id,'identity-b'); return dir; },
    packedStorage: async () => null, journalStarted:false, saveJournal:async () => {}, publicationReady:false,
    publicationIndex:() => ({end:size,bytes:[]}),indexName:'index',dataName:'data',contract:{secretPath:'secret',secretKeys:[]},
    reportProgress:()=>{},advance(counter, length){ counter.completed += length; state.progress = counter.completed; },
    requireStaged:()=>({handle:{read(bytes,{at}){assert.equal(at,state.offset);assert.ok(bytes.length<=65536);return truncated ? 0 : bytes.length;}}}),
    replaceFile: async () => { assert.ok(state.flushed && state.closed);state.published = true; },
  }, 'publish');
  return {state,run:()=>publish({identityId:'identity-b',manifest:{files:[{path:'runtime/file',byteLength:size}]}})};
}

/** Copies a virtual multi-gigabyte resource in bounded ranges. */
test('browser rescue publishes 5 GiB in measured chunks to the selected identity', async () => {
  const size=5*1024**3+17;
  const {state,run}=publication(size);
  assert.equal((await run()).identityId,'identity-b');
  assert.deepEqual(state,{offset:size,progress:size,flushed:true,closed:true,published:true});
});

/** Fails truncated reads without publishing a partial index. */
test('browser rescue rejects partial copies and closes the output', async () => {
  const {state,run}=publication(65000,true);
  await assert.rejects(run(),/Incomplete OPFS/);
  assert.deepEqual(state,{offset:0,progress:0,flushed:false,closed:true,published:false});
});

const readIndex = implementation('async function readStorageIndex(', 'function processRescuePlugins(', {
  decoder:new TextDecoder(),metadataLimit:16*1024*1024,
},'readStorageIndex');

/** Keeps large resources as extents instead of materializing their payloads. */
test('browser rescue reads 5 GiB logical file metadata without reading the payload',async()=>{
  const byteLength=5*1024**3;
  const records=[['operit2.runtime.runtime/data/blob',{offset:5,byteLength,modifiedAt:1}]];
  assert.deepEqual((await readIndex(new Blob([JSON.stringify({version:2,records})]),byteLength+5)).records,records);
});

/** Bounds the index before allocating its byte buffer. */
test('browser rescue enforces the index metadata limit',async()=>{
  await assert.rejects(readIndex({size:16*1024*1024+1,arrayBuffer:()=>assert.fail()},0),/exceeds/);
});

/** Keeps ciphertext opaque, with no bytes from adjacent packed records. */
test('browser rescue bounds preference reads to the selected extent',()=>{
  const sources=new Map([['runtime/config/preferences/test.json',{source:{},extent:{offset:8,byteLength:65539}}]]);
  const readPayload=implementation('function readPayload(', 'function result(', {
    readingStaged:false,sources, read:(_,offset,length)=>[offset,length],
  },'readPayload');
  assert.deepEqual(readPayload('runtime/config/preferences/test.json',65536,65536),[65544,3]);
  assert.deepEqual(readPayload('runtime/config/preferences/test.json',65539,65536),[65547,0]);
});

/** Rejects invalid ranges before opening a publication destination. */
test('browser rescue rejects invalid packed metadata',async()=>{
  const records=[['operit2.runtime.runtime/data/record',{offset:4,byteLength:10}]];
  await assert.rejects(readIndex(new Blob([JSON.stringify({records})]),5),/Invalid runtime OPFS extent/);
});

/** Preserves private extents and omits stale portable data when replacing one identity. */
test('browser rescue retains excluded records and replaces portable records',()=>{
  const prefix='operit2.runtime.';
  const plan=implementation('function publicationIndex(', 'async function replaceFile(', {
    runtimeStoragePrefix:prefix,contract:{secretPath:'system/host-secrets.json'},metadataLimit:16*1024*1024,
    runtimePaths:()=>['runtime/private','runtime/old'],excludedPaths:()=>new Set(['runtime/private']),codec:()=>[],encoder:new TextEncoder(),
  },'publicationIndex');
  const extent={offset:0,byteLength:4,modifiedAt:1};
  const records=[[prefix+'runtime/private',extent],[prefix+'runtime/old',extent]];
  const {bytes}=plan({baseSize:4,modifiedAt:2,manifest:{files:[{path:'runtime/new',byteLength:7}]}},{records});
  assert.deepEqual(JSON.parse(new TextDecoder().decode(bytes)).records,[records[0],[prefix+'runtime/new',{offset:4,byteLength:7,modifiedAt:2}]]);
});

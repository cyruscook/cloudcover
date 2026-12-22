import test from 'node:test';
import assert from 'node:assert/strict';
import { mkdtempSync,writeFileSync,readFileSync,rmSync } from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {spawnSync} from 'node:child_process';
import {validateBaseline,extendBaseline} from './baseline.mjs';
const row=(method)=>({receiver:null,method,api_methods:[{service:'example',name:method}]});
const carrier=(name,version,method)=>({schema_version:2,provenance:{registry:'controlled fixture'},packages:[{package:name,releases:[{version,remove:[],upsert:[row(method)]}]}]});
test('whole shipped baseline validates and append retains every historical record',()=>{
 const shipped=JSON.parse(readFileSync(new URL('../data/mappings.json',import.meta.url)));
 validateBaseline(shipped);
 const merged=extendBaseline(shipped,carrier('@aws-sdk/client-reviewed-fixture','1.0.0','Read'));
 for(const p of shipped.packages)assert.deepEqual(merged.packages.find(x=>x.package===p.package),p);
 const base=carrier('@aws-sdk/client-example','1.0.0','Old');
 const next=extendBaseline(base,carrier('@aws-sdk/client-example','1.0.1','New'));
 assert.deepEqual(next.packages[0].releases[0],base.packages[0].releases[0]);
 assert.deepEqual(next.packages[0].releases[1].remove,[[null,'Old']]);
 assert.throws(()=>extendBaseline(base,base),/newer/);
 const additions=carrier('@aws-sdk/client-example','1.0.1','New');additions.packages[0].releases.push({version:'1.0.2',remove:[[null,'New']],upsert:[row('Last')]});
 const multiple=extendBaseline(base,additions);assert.deepEqual(multiple.packages[0].releases.at(-1),additions.packages[0].releases[1]);
});
test('held, malformed and conflicting baselines reject',()=>{
 for(const data of [carrier('@aws-sdk/client-marketplace-reporting','3.1185.0','Read'),carrier('@aws-sdk/client-partnercentral-analytics','3.1185.0','Read')])assert.throws(()=>validateBaseline(data),/admission blocked/);
 const b=carrier('@aws-sdk/client-example','1.0.0','Old');b.packages[0].releases[0].upsert.push(row('Old'));assert.throws(()=>validateBaseline(b),/conflicting/);
});
test('real exact-package CLI extends complete baseline; old replacement mode stays unchanged',()=>{
 const root=mkdtempSync(join(tmpdir(),'js baseline '));
 try{
 const baseline=join(root,'baseline.json'),output=join(root,'out.json'),loader=join(root,'offline.mjs');
 const base=JSON.parse(readFileSync(new URL('../data/mappings.json',import.meta.url)));const prior=structuredClone(base.packages.find(p=>p.package==='@aws-sdk/lib-dynamodb'));base.packages.push(carrier('@aws-sdk/client-retained','1.0.0','Keep').packages[0]);writeFileSync(baseline,JSON.stringify(base));
 const fixture=new URL('./fixtures/lib-dynamodb-3.8.0.json',import.meta.url).pathname;
 writeFileSync(loader,`import {readFileSync} from 'node:fs';import {gzipSync} from 'node:zlib';const f=JSON.parse(readFileSync(${JSON.stringify(fixture)},'utf8'));let blocks=[];for(const [name,text]of Object.entries(f.files)){const b=Buffer.from(text),h=Buffer.alloc(512);h.write('package/'+name);h.write(b.length.toString(8).padStart(11,'0'),124);h[156]=48;blocks.push(h,b,Buffer.alloc((512-b.length%512)%512));}const tar=gzipSync(Buffer.concat(blocks));globalThis.fetch=async u=>{if(String(u)==='https://fixture.invalid/sdk.tgz')return new Response(tar);if(String(u).includes('lib-dynamodb'))return Response.json({version:'99.0.0',dist:{tarball:'https://fixture.invalid/sdk.tgz'}});throw Error('unexpected network '+u);};`);
 const env={...process.env};delete env.CLOUDCOVER_AWS_SDK_REPOSITORY;
 const run=(args)=>spawnSync(process.execPath,['--import',loader,new URL('./generate.mjs',import.meta.url).pathname,...args,'--output',output],{env,encoding:'utf8'});
 let r=run(['--baseline',baseline,'--package','@aws-sdk/lib-dynamodb@99.0.0']);assert.equal(r.status,0,r.stderr);
 const result=JSON.parse(readFileSync(output));assert.equal(result.packages.length,base.packages.length);assert.deepEqual(result.packages.find(p=>p.package==='@aws-sdk/client-retained'),base.packages.at(-1));assert.deepEqual(result.packages.find(p=>p.package==='@aws-sdk/lib-dynamodb').releases.slice(0,prior.releases.length),prior.releases);
 r=run(['--package','@aws-sdk/lib-dynamodb@99.0.0']);assert.equal(r.status,0,r.stderr);assert.equal(JSON.parse(readFileSync(output)).packages.length,1);
 for(const contaminated of [false,true]){writeFileSync(output,'sentinel');writeFileSync(baseline,JSON.stringify(contaminated?carrier('@aws-sdk/client-marketplace-reporting','3.1185.0','Read'):base));r=run(['--baseline',baseline,'--package','@aws-sdk/lib-dynamodb@99.0.0',...(!contaminated?['--package','@aws-sdk/client-marketplace-reporting@3.1185.0']:[])]);assert.equal(r.status,1);assert.match(r.stderr,/admission blocked/);assert.equal(readFileSync(output,'utf8'),'sentinel');}
 writeFileSync(output,'sentinel');const incomplete=structuredClone(base);incomplete.packages.shift();writeFileSync(baseline,JSON.stringify(incomplete));r=run(['--baseline',baseline,'--package','@aws-sdk/lib-dynamodb@99.0.0']);assert.equal(r.status,1);assert.match(r.stderr,/every shipped history/);assert.equal(readFileSync(output,'utf8'),'sentinel');
 }finally{rmSync(root,{recursive:true,force:true});}
});

test('rebased first delta has the same canonical order as ordinary generation',()=>{
 const base=carrier('@aws-sdk/client-example','1.0.0','z');
 base.packages[0].releases[0].upsert.push(row('a'),{...row('Read'),receiver:'Z'});
 const added=carrier('@aws-sdk/client-example','1.0.1','y');
 added.packages[0].releases[0].upsert.push(row('b'),{...row('Read'),receiver:'A'});
 const delta=extendBaseline(base,added).packages[0].releases[1];
 assert.deepEqual(delta.remove,[[null,'a'],[null,'z'],['Z','Read']]);
 assert.deepEqual(delta.upsert.map(r=>[r.receiver,r.method]),[['A','Read'],[null,'b'],[null,'y']]);
});

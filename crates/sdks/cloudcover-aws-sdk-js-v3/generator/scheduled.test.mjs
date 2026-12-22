import test from "node:test";
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { mkdtempSync, mkdirSync, readFileSync, writeFileSync, readdirSync, copyFileSync, symlinkSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createHash } from "node:crypto";
import { scheduledSelection } from "./scheduled.mjs";

const row = method => ({ receiver: null, method, api_methods: [{ service: "fixture", name: method }] });
const history = (name, version) => ({ package: name, releases: [{ version, remove: [], upsert: [row("Old")] }] });
const carrier = { schema_version: 2, provenance: { source: "controlled offline test, not upstream qualification" }, packages: [
  history("@aws-sdk/lib-dynamodb", "3.8.0"),
  history("@aws-sdk/client-marketplace-reporting", "3.1184.0"),
  history("@aws-sdk/client-partnercentral-analytics", "3.1184.0"),
] };

test("scheduled reports are bounded and never classify malformed evidence as a hold", () => {
  const selected = Array.from({length: 101}, (_, i) => ({package: "@aws-sdk/client-marketplace-reporting", version: `3.${1185+i}.0`}));
  const { additions, report } = scheduledSelection(selected, carrier);
  assert.deepEqual(additions, []);
  assert.equal(report.deferred, 101);
  assert.equal(report.deferred_preview.length, 100);
  assert.equal(report.deferred_preview_truncated, true);
  assert.equal(report.selected_sha256, createHash("sha256").update(JSON.stringify(selected.map(x => [x.package,x.version]))).digest("hex"));
  for (const item of [{package: "@aws-sdk/client-marketplace-reporting", version: "bad"}, {package: "bad", version: "1.0.0"}]) {
    assert.throws(() => scheduledSelection([item], carrier), /invalid admission/);
  }
  assert.throws(() => scheduledSelection([{package: "@aws-sdk/lib-dynamodb", version: "3.7.0"}], carrier), /historical release/);
});

test("actual scheduled workflow entry retains histories, defers held releases and rejects faults atomically", () => {
  const root = mkdtempSync(join(tmpdir(), "js scheduled "));
  try {
    // Isolate the real executable with a small shipped inventory. Source modules
    // are copied unchanged; only Git/npm boundaries and bundled data are fixtures.
    const sdk = join(root, "crates/sdks/cloudcover-aws-sdk-js-v3");
    const generator = join(sdk, "generator"), source = join(root, "upstream");
    mkdirSync(generator, {recursive:true}); mkdirSync(join(sdk,"data")); mkdirSync(source);
    for (const name of readdirSync(import.meta.dirname).filter(n => n.endsWith(".mjs"))) copyFileSync(join(import.meta.dirname,name),join(generator,name));
    symlinkSync(join(import.meta.dirname,"node_modules"),join(generator,"node_modules"));
    copyFileSync(new URL("../release-admission.json",import.meta.url),join(sdk,"release-admission.json"));
    const baseline = join(sdk,"data/mappings.json"), output = join(root,"out.json");
    writeFileSync(baseline,JSON.stringify(carrier));
    const manifest=join(sdk,'metadata-manifest.json');
    const bindBaseline=()=>writeFileSync(manifest,JSON.stringify({sources:{'data/mappings.json':createHash('sha256').update(readFileSync(baseline)).digest('hex')}}));
    bindBaseline();
    const git = (...args) => execFileSync("git",["-C",source,...args],{encoding:"utf8"});
    git("init","-b","main");
    for (const p of carrier.packages) {
      const directory = p.package.endsWith("lib-dynamodb") ? "lib/lib-dynamodb" : `clients/${p.package.split("/")[1]}`;
      mkdirSync(join(source,directory),{recursive:true});
      writeFileSync(join(source,directory,"package.json"),JSON.stringify({name:p.package,version:"0.0.1"}));
    }
    git("add","."); git("-c","user.name=Test","-c","user.email=test@example.invalid","commit","-m","controlled discovery"); git("tag","v0.0.1");
    const loader = join(root,"offline.mjs"), metadata = join(root,"metadata.json");
    const fixture = new URL("./fixtures/lib-dynamodb-3.8.0.json",import.meta.url).pathname;
    writeFileSync(loader, `
      import { readFileSync } from 'node:fs'; import { gzipSync } from 'node:zlib';
      const fixture=JSON.parse(readFileSync(${JSON.stringify(fixture)},'utf8'));
      const blocks=[];for(const [name,text] of Object.entries(fixture.files)) {
        const b=Buffer.from(text),h=Buffer.alloc(512);h.write('package/'+name);h.write(b.length.toString(8).padStart(11,'0'),124);h[156]=48;blocks.push(h,b,Buffer.alloc((512-b.length%512)%512));
      }
      const tar=gzipSync(Buffer.concat(blocks));
      globalThis.fetch=async u=>{
        const text=String(u),mode=process.env.FIXTURE_FAILURE;
        if(text==='https://fixture.invalid/sdk.tgz') {
          if(mode==='404')return new Response('',{status:404});
          if(mode==='invalid-tar')return new Response('bad archive');
          return new Response(tar);
        }
        const all=JSON.parse(readFileSync(${JSON.stringify(metadata)},'utf8'));
        const name=decodeURIComponent(new URL(text).pathname.slice(1));
        if(Object.hasOwn(all,name))return Response.json(all[name]);
        throw Error('unexpected network '+text);
      };`);
    const discovery = (withAddition=true) => Object.fromEntries(carrier.packages.map(p=> {
      const versions=p.package.endsWith('lib-dynamodb') ? (withAddition?['3.8.0','99.0.0']:['3.8.0']) : ['3.1184.0','3.1185.0'];
      return [p.package,{name:p.package,versions:Object.fromEntries(versions.map(version=>[version,{name:p.package,version,dist:{tarball:'https://fixture.invalid/sdk.tgz'}}]))}];
    }));
    const workflow=readFileSync(new URL('../../../../.github/workflows/update-aws-sdk-js-v3-data.yml',import.meta.url),'utf8');
    const step=workflow.match(/- name: Generate stable package proposal\n[\s\S]*?        run: \|\n([\s\S]*?)\n      - name:/)[1].split('\n').map(line=>line.slice(10)).join('\n');
    const env={...process.env,CLOUDCOVER_AWS_SDK_REPOSITORY:source,NODE_OPTIONS:`--import=${JSON.stringify(loader)}`,GENERATION_EVENT:'schedule'};
    // Run exactly the workflow shell, redirecting only its default output path.
    const invoke=(extra={})=>spawnSync('bash',['-e','-c',step.replaceAll('generate.mjs --','generate.mjs --output out.json --')],{cwd:root,env:{...env,...extra},encoding:'utf8'});
    writeFileSync(metadata,JSON.stringify(discovery()));
    let result=invoke(); assert.equal(result.status,0,result.stderr);
    const report=JSON.parse(result.stderr.split('\n').find(l=>l.startsWith('{')));
    assert.equal(report.deferred,2); assert.equal(report.retained,3); assert.equal(report.additions,1);
    assert.equal(report.baseline_sha256,createHash('sha256').update(readFileSync(baseline)).digest('hex'));
    const generated=JSON.parse(readFileSync(output));
    for(const old of carrier.packages) assert.deepEqual(generated.packages.find(p=>p.package===old.package).releases.slice(0,old.releases.length),old.releases);
    assert.equal(generated.packages.length,carrier.packages.length);
    assert.equal(generated.packages.find(p=>p.package==='@aws-sdk/lib-dynamodb').releases.length,2);
    assert.ok(generated.packages.find(p=>p.package==='@aws-sdk/lib-dynamodb').releases.at(-1).upsert.length>1);
    const first=readFileSync(output,'utf8');result=invoke();assert.equal(result.status,0,result.stderr);assert.equal(readFileSync(output,'utf8'),first);
    // The manual branch still refuses the entire held selection.
    writeFileSync(output,'sentinel');result=invoke({GENERATION_EVENT:'workflow_dispatch'});assert.equal(result.status,1);assert.match(result.stderr,/admission blocked/);assert.equal(readFileSync(output,'utf8'),'sentinel');
    // No additions means no replacement, including when the output does not exist.
    writeFileSync(metadata,JSON.stringify(discovery(false)));result=invoke();assert.equal(result.status,0,result.stderr);assert.match(result.stderr,/unchanged/);assert.equal(readFileSync(output,'utf8'),'sentinel');
    rmSync(output);result=invoke();assert.equal(result.status,0,result.stderr);assert.throws(()=>readFileSync(output),/ENOENT/);
    for(const failure of ['404','invalid-tar','missing-tarball','missing-versions','bad-version','bad-record','held-baseline','corrupt-baseline','checksum-baseline','unknown-package']) {
      const data=discovery(); const lib=data['@aws-sdk/lib-dynamodb'];writeFileSync(baseline,JSON.stringify(carrier));bindBaseline();
      if(failure==='missing-tarball')delete lib.versions['99.0.0'].dist;
      if(failure==='missing-versions')delete lib.versions;
      if(failure==='bad-version')lib.versions.invalid={};
      if(failure==='bad-record')lib.versions['99.0.0'].version='98.0.0';
      if(failure==='held-baseline'){const b=structuredClone(carrier);b.packages[1].releases[0].version='3.1185.0';writeFileSync(baseline,JSON.stringify(b));bindBaseline();}
      if(failure==='corrupt-baseline')writeFileSync(baseline,'{');
      if(failure==='checksum-baseline'){const b=structuredClone(carrier);b.packages.pop();writeFileSync(baseline,JSON.stringify(b));}
      if(failure==='unknown-package')delete data['@aws-sdk/lib-dynamodb'];
      writeFileSync(metadata,JSON.stringify(data));writeFileSync(output,'sentinel');result=invoke({FIXTURE_FAILURE:failure});
      assert.equal(result.status,1,`${failure}: ${result.stderr}`);assert.equal(readFileSync(output,'utf8'),'sentinel',failure);
      assert.throws(()=>readFileSync(`${output}.tmp`),/ENOENT/);
    }
    // Optional local handoff lets the actual Rust build consumer validate this exact carrier.
    if(process.env.CLOUDCOVER_SCHEDULED_TEST_ARTIFACT)writeFileSync(process.env.CLOUDCOVER_SCHEDULED_TEST_ARTIFACT,first);
  } finally { rmSync(root,{recursive:true,force:true}); }
});

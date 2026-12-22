import assert from "node:assert/strict";
import test from "node:test";
import { mkdtempSync, writeFileSync, readFileSync, rmSync } from "node:fs";
import { join } from "node:path";
import { tmpdir } from "node:os";
import { spawnSync } from "node:child_process";
import { assertAdmitted } from "./admission.mjs";

test("exact packages and floors refuse entire current/future releases, retaining older versions", () => {
  for (const pkg of ["@aws-sdk/client-marketplace-reporting", "@aws-sdk/client-partnercentral-analytics"]) {
    assertAdmitted({package:pkg, version:"3.1184.0"});
    for (const version of ["3.1185.0", "3.1186.0", "4.0.0"]) assert.throws(() => assertAdmitted({package:pkg, version}), /SDK release admission blocked/);
  }
  assertAdmitted({package:"@aws-sdk/client-marketplace-catalog", version:"3.1185.0"});
});

test("real mixed generator preflight neither fetches packages nor overwrites output", () => {
  const root = mkdtempSync(join(tmpdir(), "sdk admission "));
  try {
    const out = join(root, "mappings.json");
    const boundary = join(root, "offline.mjs");
    writeFileSync(boundary, 'globalThis.fetch = () => { throw new Error("unexpected network request"); };');
    const env = {...process.env};
    delete env.CLOUDCOVER_AWS_SDK_REPOSITORY;
    for (const pkg of ["@aws-sdk/client-marketplace-reporting", "@aws-sdk/client-partnercentral-analytics"]) {
      writeFileSync(out, "unchanged previous output\n");
      const result = spawnSync(process.execPath, ["--import", boundary, new URL("generate.mjs", import.meta.url).pathname, "--package", "@aws-sdk/client-s3@3.1185.0", "--package", `${pkg}@3.1185.0`, "--output", out], {env, encoding:"utf8"});
      assert.equal(result.status, 1);
      assert.equal(result.stdout, "");
      assert.match(result.stderr, /SDK release admission blocked/);
      assert.doesNotMatch(result.stderr, /unexpected network request/);
      assert.equal(readFileSync(out,"utf8"), "unchanged previous output\n");
    }
  } finally { rmSync(root, {recursive:true, force:true}); }
});

import assert from "node:assert/strict";
import { test } from "node:test";
import { parseApiCatalog, parseTerraformRows, parseTerraformSnapshot } from "../src/lib/catalog.ts";
import { mappingSelection, resourceMappings } from "../src/lib/mappings.ts";

const catalog = parseApiCatalog({
  schema_version: 2,
  iam_permissions: ["s3:GetBucketLocation"],
  api_methods: [["s3", "GetBucketLocation", [0]]],
});
function parse(rows) {
  return parseTerraformRows({ schema_version: 2, rows }, catalog.apiMethods.length);
}

test("an incomplete lifecycle cannot be copied even when the known action matches the search", () => {
  const rows = parse([
    ["aws_example", "create", [], ["example:Create"]],
    ["aws_example", "delete", [], []],
    ["aws_example", "read", [0], []],
    ["aws_example", "update", [0], ["example:Update"]],
  ]);
  const mappings = resourceMappings(rows, catalog);
  const select = (step, query = "") => mappingSelection(mappings, catalog, rows, query, step);
  assert.deepEqual(select().missing, ["example:Create", "example:Update"]);
  assert.equal(select().canCopy, false);
  assert.deepEqual(select("create").missing, ["example:Create"]);
  assert.deepEqual(select("delete").missing, []);
  assert.equal(select("delete").canCopy, false);
  assert.equal(select("read").canCopy, true);
  const filtered = select("update", "location");
  assert.equal(filtered.visible.length, 1);
  assert.equal(filtered.canCopy, false);
  assert.deepEqual(filtered.missing, ["example:Update"]);
  assert.equal(mappingSelection(mappings, catalog, undefined, "").canCopy, true);
});

test("versions can differ only in the missing calls for the same resource, step and indexed actions", () => {
  const rows = [
    ["aws_example", "create", [0], []],
    ["aws_example", "create", [0], ["example:Create"]],
    ["aws_example", "create", [0], ["example:Create", "example:Read"]],
  ];
  assert.equal(parse(rows).length, 3);
  assert.throws(() => parse(rows.toReversed()), /sorted and unique/);
  assert.throws(() => parse([rows[1], rows[1]]), /sorted and unique/);
});

test("stale or malformed snapshots cannot silently claim complete provider mappings", () => {
  const old = ["aws_example", "create", [0]];
  assert.throws(() => parseTerraformRows({ schema_version: 1, rows: [old] }, 1), /schema version/);
  assert.throws(() => parseTerraformSnapshot({ schema_version: 1, version: "a", row_ids: [0] }, "a", 1), /schema version/);
  assert.throws(() => parse([old]), /wrong shape/);
  for (const missing of [null, [0], [""], ["example:"], ["b:B", "a:A"], ["a:A", "a:A"]]) {
    assert.throws(() => parse([[...old, missing]]));
  }
});

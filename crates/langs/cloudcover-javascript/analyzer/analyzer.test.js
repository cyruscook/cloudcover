'use strict';

const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { spawnSync } = require('node:child_process');
const test = require('node:test');

const analyzer = fs.readFileSync(path.join(__dirname, 'analyzer.js'), 'utf8');
const typescript = path.resolve(__dirname, '../../../../site/node_modules/typescript');
const dynamodbFixture = path.join(__dirname, 'fixtures/dynamodb');

function fixture(files, { sdk = true } = {}) {
  assert.ok(fs.existsSync(typescript), `project TypeScript dependency is missing at ${typescript}`);
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'cloudcover-javascript-'));
  fs.mkdirSync(path.join(root, 'node_modules'), { recursive: true });
  fs.symlinkSync(typescript, path.join(root, 'node_modules', 'typescript'), 'dir');

  if (sdk) {
    const packageRoot = path.join(root, 'node_modules', '@aws-sdk', 'client-test');
    fs.mkdirSync(packageRoot, { recursive: true });
    fs.writeFileSync(path.join(packageRoot, 'package.json'), JSON.stringify({
      name: '@aws-sdk/client-test',
      version: '3.0.0',
      types: 'index.d.ts',
      main: 'index.js',
    }));
    fs.writeFileSync(path.join(packageRoot, 'index.js'), '');
    fs.writeFileSync(path.join(packageRoot, 'index.d.ts'), `
      export declare class GetObjectCommand { constructor(input: unknown); }
      export declare class PutObjectCommand { constructor(input: unknown); }
      export declare class S3Client {
        constructor(config: unknown);
        send(command: unknown): Promise<TestOutput>;
        destroy(): void;
      }
      export interface S3 {
        getObject(input: unknown): Promise<unknown>;
        putObject(input: unknown): Promise<unknown>;
      }
      export declare class S3 extends S3Client implements S3 {}
      export declare const paginateListObjects: (config: unknown, input: unknown) => Promise<unknown>;
      export declare const waitForBucketExists: (config: unknown, input: unknown) => Promise<unknown>;
      export declare const waitUntilBucketExists: (config: unknown, input: unknown) => Promise<unknown>;
      export interface TestOutput {
        TableNames?: string[];
        Item?: Record<string, any>;
        RequiredNames: string[];
      }
      export interface TypeOnly {}
    `);
  }

  for (const [name, contents] of Object.entries(files)) {
    const target = path.join(root, name);
    fs.mkdirSync(path.dirname(target), { recursive: true });
    fs.writeFileSync(target, contents);
  }
  return root;
}

function analyze(root) {
  const result = spawnSync(process.execPath, ['-e', analyzer, root], { encoding: 'utf8' });
  assert.equal(result.status, 0, result.stderr);
  return JSON.parse(result.stdout);
}

function methodNames(result) {
  return result.methods.map(({ receiver, name }) => receiver ? `${receiver}.${name}` : name);
}

function documentFixture(files) {
  const root = fixture(files, { sdk: false });
  fs.symlinkSync(path.join(dynamodbFixture, 'node_modules/@aws-sdk'), path.join(root, 'node_modules/@aws-sdk'), 'dir');
  return root;
}

test('real DynamoDB declarations preserve document response values and low-level operations', () => {
  const result = analyze(dynamodbFixture);
  assert.equal(result.error, undefined);
  assert.deepEqual(methodNames(result), ['DescribeTableCommand', 'GetCommand']);
  assert.deepEqual(result.modules, [
    { path: '@aws-sdk/client-dynamodb', version: '3.1137.0' },
    { path: '@aws-sdk/lib-dynamodb', version: '3.1137.0' },
  ]);
});

test('document convenience methods, command variables, aliases, CommonJS, and paginators', (t) => {
  const root = documentFixture({
    'main.ts': `
      import { DynamoDBClient as Client } from "@aws-sdk/client-dynamodb";
      import { DynamoDBDocument as Document, DynamoDBDocumentClient, GetCommand as Read } from "@aws-sdk/lib-dynamodb";
      import * as sdk from "@aws-sdk/lib-dynamodb";
      const client = new Client({});
      const document = Document.from(client);
      document.get({ TableName: "test", Key: { id: "1" } });
      document.put({ TableName: "test", Item: { id: "1" } });
      const command = new Read({ TableName: "test", Key: { id: "1" } });
      DynamoDBDocumentClient.from(client).send(command);
      sdk.paginateQuery({ client: document }, { TableName: "test" });
    `,
    'common.cjs': `
      const { DynamoDBClient } = require("@aws-sdk/client-dynamodb");
      const { DynamoDBDocument: Doc, DeleteCommand: Remove } = require("@aws-sdk/lib-dynamodb");
      const sdk = require("@aws-sdk/lib-dynamodb");
      const document = Doc.from(new DynamoDBClient({}));
      document.delete({ TableName: "test", Key: { id: "1" } });
      document.send(new Remove({ TableName: "test", Key: { id: "1" } }));
      sdk.paginateScan({ client: document }, { TableName: "test" });
    `,
  });
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const result = analyze(root);
  assert.equal(result.error, undefined);
  assert.deepEqual(new Set(methodNames(result)), new Set([
    'GetCommand', 'DeleteCommand', 'DynamoDBDocument.get', 'DynamoDBDocument.put',
    'DynamoDBDocument.delete', 'paginateQuery', 'paginateScan',
  ]));
});

test('document factories and lifecycle helpers require no API permissions', (t) => {
  const root = documentFixture({
    'main.ts': `
      import { DynamoDBClient } from "@aws-sdk/client-dynamodb";
      import { DynamoDBDocument, DynamoDBDocumentClient, NumberValue } from "@aws-sdk/lib-dynamodb";
      const client = new DynamoDBClient({});
      DynamoDBDocument.from(client).destroy();
      DynamoDBDocumentClient.from(client).destroy();
      client.destroy();
      NumberValue.from("123").toBigInt();
      new NumberValue("123").toAttributeValue();
    `,
  });
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  assert.deepEqual(analyze(root), { methods: [], modules: [] });
});

test('unknown document commands and paginators still fail closed', (t) => {
  for (const expression of ['new sdk.UnknownCommand({})', 'sdk.paginateUnknown({}, {})']) {
    const root = documentFixture({ 'main.ts': `import * as sdk from "@aws-sdk/lib-dynamodb"; ${expression};` });
    t.after(() => fs.rmSync(root, { recursive: true, force: true }));
    assert.match(analyze(root).error, /has no runtime export/);
  }
});

test('analyzes JavaScript included by an empty jsconfig', (t) => {
  const root = fixture({
    'jsconfig.json': '{}',
    'main.js': 'import { GetObjectCommand } from "@aws-sdk/client-test"; new GetObjectCommand({});',
  });
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));

  assert.deepEqual(methodNames(analyze(root)), ['GetObjectCommand']);
});

test('follows imported project sources without scanning excluded files', (t) => {
  const root = fixture({
    'tsconfig.json': JSON.stringify({ compilerOptions: { module: 'NodeNext' }, files: ['main.ts'] }),
    'main.ts': 'import "./worker.js";',
    'worker.ts': 'import { GetObjectCommand } from "@aws-sdk/client-test"; new GetObjectCommand({});',
    'excluded.ts': 'import { PutObjectCommand } from "@aws-sdk/client-test"; new PutObjectCommand({});',
  });
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));

  assert.deepEqual(methodNames(analyze(root)), ['GetObjectCommand']);
});

test('recognizes legacy waitFor helpers from SDK declarations', (t) => {
  const root = fixture({
    'main.ts': 'import { waitForBucketExists } from "@aws-sdk/client-test"; waitForBucketExists({}, {});',
  });
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));

  assert.deepEqual(methodNames(analyze(root)), ['waitForBucketExists']);
});

test('does not report client lifecycle methods as aggregate operations', (t) => {
  const root = fixture({
    'main.ts': `
      import { S3Client, GetObjectCommand } from "@aws-sdk/client-test";
      const client = new S3Client({});
      client.send(new GetObjectCommand({}));
      client.destroy();
    `,
  });
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));

  assert.deepEqual(methodNames(analyze(root)), ['GetObjectCommand']);
});

test('fails closed for unresolved runtime AWS modules and missing runtime exports', (t) => {
  const unresolved = fixture({
    'main.ts': 'import { MissingCommand } from "@aws-sdk/client-missing"; new MissingCommand({});',
  });
  const missingExport = fixture({
    'main.ts': 'import { MissingCommand } from "@aws-sdk/client-test"; new MissingCommand({});',
  });
  t.after(() => fs.rmSync(unresolved, { recursive: true, force: true }));
  t.after(() => fs.rmSync(missingExport, { recursive: true, force: true }));

  const unresolvedResult = analyze(unresolved);
  assert.equal(typeof unresolvedResult.error, 'string');
  assert.match(unresolvedResult.error, /@aws-sdk\/client-missing/);
  assert.match(unresolvedResult.error, /main\.ts/);

  const missingExportResult = analyze(missingExport);
  assert.equal(typeof missingExportResult.error, 'string');
  assert.match(missingExportResult.error, /MissingCommand/);
  assert.match(missingExportResult.error, /main\.ts/);
});

test('preserves named, namespace, aliased, and CommonJS SDK operations', (t) => {
  const root = fixture({
    'named.ts': `
      import { S3 as NamedS3, GetObjectCommand as AliasedCommand } from "@aws-sdk/client-test";
      import * as sdk from "@aws-sdk/client-test";
      new NamedS3({}).getObject({});
      new AliasedCommand({});
      sdk.waitUntilBucketExists({}, {});
      sdk.paginateListObjects({}, {});
    `,
    'common.cjs': `
      const { S3: CommonS3 } = require("@aws-sdk/client-test");
      new CommonS3({}).putObject({});
    `,
  });
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));

  assert.deepEqual(new Set(methodNames(analyze(root))), new Set([
    'GetObjectCommand',
    'paginateListObjects',
    'S3.getObject',
    'S3.putObject',
    'waitUntilBucketExists',
  ]));
});

test('ignores unresolved type-only AWS imports', (t) => {
  const root = fixture({
    'main.ts': 'import type { Missing } from "@aws-sdk/client-missing"; const value: Missing | undefined = undefined;',
  });
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));

  assert.deepEqual(analyze(root), { methods: [], modules: [] });
});


test('SDK response properties are values, not module exports or SDK operations', (t) => {
  const root = fixture({
    'tsconfig.json': JSON.stringify({ compilerOptions: { strict: true, target: 'ES2022' } }),
    'main.ts': `
      import { S3Client, GetObjectCommand } from "@aws-sdk/client-test";
      const client = new S3Client({});
      export async function read() {
        const response = await client.send(new GetObjectCommand({}));
        const count = response.TableNames?.length;
        const asserted = response.TableNames!.length;
        const names = response.TableNames ?? [];
        const direct = response.RequiredNames.map(name => name.toUpperCase());
        const optional = response.TableNames?.map(name => name.toLowerCase());
        const item = response.Item?.access_token;
        if (!response.Item) return { count, asserted, names, direct, optional, item };
        return response.Item.access_token;
      }
    `,
  });
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));

  const result = analyze(root);
  assert.equal(result.error, undefined);
  assert.deepEqual(methodNames(result), ['GetObjectCommand']);
});

test('missing namespace exports still fail closed for ESM and CommonJS', (t) => {
  for (const statement of [
    'import * as sdk from "@aws-sdk/client-test"; sdk.MissingCommand;',
    'import * as sdk from "@aws-sdk/client-test"; sdk?.MissingCommand;',
    'import * as sdk from "@aws-sdk/client-test"; sdk["MissingCommand"];',
    'const sdk = require("@aws-sdk/client-test"); sdk.MissingCommand;',
  ]) {
    const root = fixture({ [statement.startsWith('const') ? 'main.cjs' : 'main.ts']: statement });
    t.after(() => fs.rmSync(root, { recursive: true, force: true }));
    assert.match(analyze(root).error, /no runtime export MissingCommand/);
  }
});

test('unresolved commands passed to SDK send still fail closed', (t) => {
  const root = fixture({
    'main.ts': `
      import { S3Client } from "@aws-sdk/client-test";
      const client = new S3Client({});
      declare const command: unknown;
      client.send(command);
    `,
  });
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  assert.match(analyze(root).error, /could not resolve the AWS SDK command passed to send/);
});


test('re-exported SDK namespaces retain their module identity', (t) => {
  for (const use of ['new sdk.GetObjectCommand({});', 'sdk.MissingCommand;']) {
    const root = fixture({
      'bridge.ts': 'export * as sdk from "@aws-sdk/client-test";',
      'main.ts': `import { sdk } from "./bridge"; ${use}`,
    });
    t.after(() => fs.rmSync(root, { recursive: true, force: true }));
    const result = analyze(root);
    if (use.startsWith('new')) assert.deepEqual(methodNames(result), ['GetObjectCommand']);
    else assert.match(result.error, /no runtime export MissingCommand/);
  }
});

test('missing project inputs and syntax errors do not yield a partial policy', (t) => {
  for (const [files, diagnostic] of [
    [{ 'tsconfig.json': JSON.stringify({ files: ['main.ts', 'worker.ts'] }) }, /worker\.ts/],
    [{ 'tsconfig.json': JSON.stringify({ files: [], references: [{ path: './app' }] }) }, /referenced project/],
    [{ 'main.js': 'const unfinished = ;' }, /main\.js:1/],
    [{ 'worker.ts': 'export const unfinished = ;' }, /worker\.ts:1/],
  ]) {
    const root = fixture({
      'main.ts': 'import { GetObjectCommand } from "@aws-sdk/client-test"; new GetObjectCommand({});',
      ...files,
    });
    t.after(() => fs.rmSync(root, { recursive: true, force: true }));
    const result = analyze(root);
    assert.match(result.error, diagnostic);
    assert.equal(result.methods, undefined);
  }
});

test('resolves commands through parentheses and erased TypeScript assertions', (t) => {
  const root = fixture({
    'main.ts': `
      import { S3Client, GetObjectCommand, PutObjectCommand } from "@aws-sdk/client-test";
      const client = new S3Client({});
      client.send((new GetObjectCommand({}) as GetObjectCommand));
      const command = (new PutObjectCommand({}) satisfies PutObjectCommand);
      client.send(command!);
    `,
  });
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  assert.deepEqual(methodNames(analyze(root)), ['GetObjectCommand', 'PutObjectCommand']);
});

test('literal element access retains SDK commands, helpers and aggregate methods', (t) => {
  const root = fixture({
    'main.ts': `
      import * as sdk from "@aws-sdk/client-test";
      new sdk["GetObjectCommand"]({});
      sdk["waitUntilBucketExists"]({}, {});
      new sdk.S3({})["putObject"]({});
      const ordinary = { PutObjectCommand: class {} };
      new ordinary["PutObjectCommand"]();
    `,
  });
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  assert.deepEqual(new Set(methodNames(analyze(root))), new Set([
    'GetObjectCommand', 'waitUntilBucketExists', 'S3.putObject',
  ]));
});

#!/usr/bin/env node
/**
 * Generate exact AWS SDK for JavaScript v3 operation mappings from version-matched
 * AWS SDK Git source, with npm tarballs as an explicit fallback for releases
 * unavailable in the repository history.
 */
import { createHash } from "node:crypto";
import { gunzipSync } from "node:zlib";
import { mkdir, rename, writeFile, readFile } from "node:fs/promises";
import { dirname, resolve } from "node:path";
import { inspectFiles, compareMappings } from "./mappings.mjs";
import { openSourceRepository } from "./source-repository.mjs";

import { scheduledSelection } from "./scheduled.mjs";
import { assertAdmitted } from "./admission.mjs";

import { validateBaseline, extendBaseline, requireShippedHistories } from "./baseline.mjs";

const REGISTRY = "https://registry.npmjs.org";

function usage() {
  return `Usage: node generate.mjs [--latest|--all] [--package NAME@VERSION ...] [--package-history NAME ...] [--output FILE]\n\n` +
    `--scheduled proposes only new admitted releases, retains shipped histories and reports known whole-release deferrals.\n` +
    `--latest generates the latest published version of every current @aws-sdk/client-* package and @aws-sdk/lib-dynamodb using AWS SDK Git source.\n` +
    `--all generates every stable published version of current and historical supported packages using AWS SDK Git source.\n` +
    `--package-history generates every stable version of the named package from npm (or CLOUDCOVER_AWS_SDK_REPOSITORY).\n` +
    `--baseline PATH retains a validated complete inventory while appending exact --package releases.\n` +
    `--package accepts an exact package/version, for example @aws-sdk/client-s3@3.XXX.X.`;
}

function parseArguments(argv) {
  const packages = [];
  const histories = [];
  let baseline;
  let scheduled = false;
  let latest = false;
  let all = false;
  let output = resolve(import.meta.dirname, "../data/mappings.json");
  for (let index = 0; index < argv.length; index += 1) {
    const argument = argv[index];
    if (argument === "--scheduled") {
      scheduled = true;
    } else if (argument === "--baseline") {
      const path = argv[++index];
      if (!path || path.startsWith("--")) throw new Error("--baseline requires PATH");
      baseline = resolve(path);
    } else if (argument === "--latest") {
      latest = true;
    } else if (argument === "--all") {
      all = true;
    } else if (argument === "--package-history") {
      const name = argv[++index];
      if (!name || name.startsWith("--")) throw new Error("--package-history requires NAME");
      histories.push(name);
    } else if (argument === "--package") {
      const value = argv[++index];
      if (!value) throw new Error("--package requires NAME@VERSION");
      const separator = value.lastIndexOf("@");
      if (separator <= 0 || separator === value.length - 1) {
        throw new Error(`--package must be NAME@VERSION, got ${value}`);
      }
      packages.push({ package: value.slice(0, separator), version: value.slice(separator + 1) });
    } else if (argument === "--output") {
      output = resolve(argv[++index] ?? "");
      if (!output) throw new Error("--output requires a file path");
    } else if (argument === "--help" || argument === "-h") {
      process.stdout.write(`${usage()}\n`);
      process.exit(0);
    } else {
      throw new Error(`unknown argument ${argument}`);
    }
  }
  if (scheduled) {
    if (latest || all || baseline || packages.length || histories.length) throw new Error("--scheduled cannot be combined with other selections or --baseline");
    all = true;
    baseline = new URL("../data/mappings.json", import.meta.url);
  }
  if (latest && all) throw new Error("--latest and --all cannot be combined");
  if (!latest && !all && packages.length === 0 && histories.length === 0) {
    throw new Error("select --latest, --all, --package-history, or at least one --package");
  }
  if (baseline && !scheduled && (latest || all || histories.length || !packages.length)) throw new Error("--baseline requires exact --package selections only");
  return { latest, all, output, packages, histories, baseline, scheduled };
}

async function json(url) {
  const response = await fetch(url, { headers: { accept: "application/json" } });
  if (!response.ok) throw new Error(`${url}: ${response.status} ${response.statusText}`);
  return response.json();
}


async function selectedPackages(selection, sourceRepository, requestedNames, strict = false) {
  const names = requestedNames ?? await sourceRepository.packageNames({ includeHistorical: selection === "all" });
  const packages = [];
  for (let index = 0; index < names.length; index += 8) {
    const batch = names.slice(index, index + 8);
    packages.push(...(await Promise.all(batch.map(async (packageName) => {
      const metadata = await json(`${REGISTRY}/${encodeURIComponent(packageName)}`);
      if (strict && (metadata.name !== packageName || !metadata.versions || typeof metadata.versions !== "object" || Array.isArray(metadata.versions) || !Object.keys(metadata.versions).some(isStableVersion))) throw new Error(`invalid discovery metadata: ${packageName}`);
      const versions = metadata.versions ?? {};
      if (strict) for (const [version, record] of Object.entries(versions)) {
        if (!isStableVersion(version)) {
          if (!/^(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)-[0-9A-Za-z.-]+$/.test(version)) throw new Error(`invalid discovery version: ${packageName}@${version}`);
          continue;
        }
        if (!record || record.version !== version || record.name !== packageName) throw new Error(`invalid discovery release: ${packageName}@${version}`);
      }
      if (selection === "latest") {
        const version = metadata["dist-tags"]?.latest;
        const tarball = typeof version === "string" ? versions[version]?.dist?.tarball : undefined;
        return typeof version === "string" ? [{ package: packageName, version, tarball }] : [];
      }
      return Object.keys(versions)
        .filter(isStableVersion)
        .sort(compareVersions)
        .map((version) => ({ package: packageName, version, tarball: versions[version]?.dist?.tarball }));
    }))).flat());
  }
  return packages.sort(comparePackageVersions);
}

function isStableVersion(version) {
  return /^(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)$/.test(version);
}

function compareVersions(left, right) {
  const leftParts = left.split(".").map(BigInt);
  const rightParts = right.split(".").map(BigInt);
  for (let index = 0; index < 3; index += 1) {
    if (leftParts[index] !== rightParts[index]) return leftParts[index] < rightParts[index] ? -1 : 1;
  }
  return 0;
}

function comparePackageVersions(left, right) {
  return left.package.localeCompare(right.package) || compareVersions(left.version, right.version);
}

function untar(gzip, prefix = "package/") {
  const bytes = gunzipSync(gzip);
  const files = new Map();
  for (let offset = 0; offset + 512 <= bytes.length;) {
    const header = bytes.subarray(offset, offset + 512);
    if (header.every((byte) => byte === 0)) break;
    const name = readTarString(header, 0, 100);
    const headerPrefix = readTarString(header, 345, 155);
    const sizeText = readTarString(header, 124, 12).trim();
    const size = Number.parseInt(sizeText || "0", 8);
    if (!Number.isSafeInteger(size) || size < 0) throw new Error(`invalid tar entry size for ${name}`);
    const fullName = headerPrefix ? `${headerPrefix}/${name}` : name;
    const contentStart = offset + 512;
    const contentEnd = contentStart + size;
    if (contentEnd > bytes.length) throw new Error(`truncated tar entry ${fullName}`);
    if (header[156] === 48 && fullName.startsWith(prefix)) {
      files.set(fullName.slice(prefix.length), Buffer.from(bytes.subarray(contentStart, contentEnd)).toString("utf8"));
    }
    offset = contentStart + Math.ceil(size / 512) * 512;
  }
  return files;
}

function readTarString(bytes, offset, length) {
  const end = bytes.subarray(offset, offset + length).indexOf(0);
  return Buffer.from(bytes.subarray(offset, end < 0 ? offset + length : offset + end)).toString("utf8");
}

async function packageFiles(packageVersion) {
  let tarball = packageVersion.tarball;
  if (!tarball) {
    const metadata = await json(`${REGISTRY}/${encodeURIComponent(packageVersion.package)}/${encodeURIComponent(packageVersion.version)}`);
    if (metadata.version !== packageVersion.version) {
      throw new Error(`${packageVersion.package}@${packageVersion.version}: registry returned ${metadata.version}`);
    }
    tarball = metadata.dist?.tarball;
  }
  if (!tarball) throw new Error(`${packageVersion.package}@${packageVersion.version}: missing tarball`);
  const response = await fetch(tarball);
  if (!response.ok) throw new Error(`${packageVersion.package}@${packageVersion.version}: tarball ${response.status} ${response.statusText}`);
  return untar(Buffer.from(await response.arrayBuffer()));
}


async function inspectPackage(packageVersion, sourceRepository, mappingCache) {
  const source = sourceRepository ? await sourceRepository.snapshot(packageVersion) : null;
  if (source) {
    const cached = mappingCache.get(source.key);
    if (cached) return { ...packageVersion, mappings: cached };
    const snapshot = inspectFiles(packageVersion, await source.files());
    mappingCache.set(source.key, snapshot.mappings);
    return snapshot;
  }
  return inspectFiles(packageVersion, await packageFiles(packageVersion));
}
function mappingKey(mapping) {
  return JSON.stringify([mapping.receiver, mapping.method]);
}

function packageHistory(packageName, snapshots) {
  const state = new Map();
  const releases = [];
  for (const snapshot of snapshots.sort(comparePackageVersions)) {
    const next = new Map(snapshot.mappings.map((mapping) => [mappingKey(mapping), mapping]));
    const remove = [...state]
      .filter(([key]) => !next.has(key))
      .map(([, mapping]) => [mapping.receiver, mapping.method]);
    const upsert = [...next]
      .filter(([key, mapping]) => JSON.stringify(state.get(key)) !== JSON.stringify(mapping))
      .map(([, mapping]) => mapping);
    remove.sort((left, right) => String(left[0]).localeCompare(String(right[0])) || left[1].localeCompare(right[1]));
    upsert.sort(compareMappings);
    releases.push({ version: snapshot.version, remove, upsert });
    state.clear();
    for (const [key, mapping] of next) state.set(key, mapping);
  }
  return { package: packageName, releases };
}

async function run() {
  const options = parseArguments(process.argv.slice(2));
  const baselineBytes = options.baseline ? await readFile(options.baseline, "utf8") : null;
  if (options.scheduled) {
    const manifest = JSON.parse(await readFile(new URL("../metadata-manifest.json", import.meta.url), "utf8"));
    const expected = manifest.sources?.["data/mappings.json"];
    if (typeof expected !== "string" || !/^[a-f0-9]{64}$/.test(expected) || createHash("sha256").update(baselineBytes).digest("hex") !== expected) throw new Error("shipped baseline checksum mismatch");
  }
  const baseline = baselineBytes ? validateBaseline(JSON.parse(baselineBytes)) : null;
  if (baseline) requireShippedHistories(baseline, JSON.parse(await readFile(new URL("../data/mappings.json", import.meta.url), "utf8")));
  const sourceRepository = options.latest || options.all || process.env.CLOUDCOVER_AWS_SDK_REPOSITORY
    ? await openSourceRepository({
      repository: process.env.CLOUDCOVER_AWS_SDK_REPOSITORY,
      cacheDir: process.env.CLOUDCOVER_AWS_SDK_CACHE ??
        resolve(process.env.HOME ?? import.meta.dirname, ".cache", "cloudcover"),
    })
    : null;
  try {
    const requested = new Map(options.packages.map((item) => [`${item.package}@${item.version}`, item]));
    if (options.histories.length > 0) {
      const selected = await selectedPackages("all", sourceRepository, options.histories);
      for (const item of selected) requested.set(`${item.package}@${item.version}`, item);
    }
    if (options.latest || options.all) {
      const selected = await selectedPackages(options.all ? "all" : "latest", sourceRepository, undefined, options.scheduled);
      for (const item of selected) requested.set(`${item.package}@${item.version}`, item);
      process.stderr.write(`selected ${requested.size} exact npm package releases\n`);
    }
    let packages = [...requested.values()].sort(comparePackageVersions);
    if (options.scheduled) {
      if (!packages.length) throw new Error("empty scheduled discovery");
      const selection = scheduledSelection(packages, baseline);
      selection.report.baseline_sha256 = createHash("sha256").update(baselineBytes).digest("hex");
      process.stderr.write(`${JSON.stringify(selection.report)}\n`);
      packages = selection.additions;
      if (!packages.length) {
        process.stderr.write("scheduled proposal unchanged; known deferrals remain held\n");
        return;
      }
    }
    // Reject the entire selection before inspection, latest-mode skipping or writes.
    for (const item of packages) assertAdmitted(item);
    const histories = [];
    let releaseCount = 0;
    const byPackage = Map.groupBy(packages, (item) => item.package);
    for (const [packageName, releases] of byPackage) {
      const snapshots = [];
      const mappingCache = new Map();
      const concurrency = 8;
      for (let index = 0; index < releases.length; index += concurrency) {
        const batch = releases.slice(index, index + concurrency);
        const outcomes = await Promise.allSettled(batch.map((item) => inspectPackage(item, sourceRepository, mappingCache)));
        for (const outcome of outcomes) {
          if (outcome.status === "fulfilled") {
            snapshots.push(outcome.value);
          } else if (!options.scheduled && (options.latest || (options.all && /tarball 404\b/.test(String(outcome.reason?.message ?? outcome.reason))))) {
            process.stderr.write(`skipping unavailable package release: ${outcome.reason?.message ?? outcome.reason}\n`);
          } else {
            throw outcome.reason;
          }
        }
        while (mappingCache.size > 16) mappingCache.delete(mappingCache.keys().next().value);
      }
      if (snapshots.length > 0) histories.push(packageHistory(packageName, snapshots));
      releaseCount += snapshots.length;
      process.stderr.write(`${packageName}: ${snapshots.length} releases (${releaseCount}/${packages.length})\n`);
    }
    let data = {
      schema_version: 2,
      provenance: {
        registry: REGISTRY,
        source: "AWS SDK Git release tags with npm tarball fallback; dist-es command builders, runtime config signingService, paginator, and waiter modules",
      },
      packages: histories,
    };
    if (baseline) data = extendBaseline(baseline, data);
    await mkdir(dirname(options.output), { recursive: true });
    const temporary = `${options.output}.tmp`;
    await writeFile(temporary, `${JSON.stringify(data, null, 2)}\n`);
    await rename(temporary, options.output);
    process.stderr.write(`wrote ${releaseCount} exact package releases across ${data.packages.length} packages\n`);
  } finally {
    await sourceRepository?.close();
  }
}

run().catch((error) => {
  process.stderr.write(`error: ${error.stack ?? error}\n`);
  process.exitCode = 1;
});

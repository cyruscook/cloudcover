import { compareMappings } from "./mappings.mjs";
import { assertAdmitted } from "./admission.mjs";

function exact(value, keys) {
  if (!value || typeof value !== "object" || Array.isArray(value) || Object.keys(value).sort().join() !== keys.sort().join()) throw new Error("invalid baseline record");
}
function version(raw) {
  if (typeof raw !== "string" || !/^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/.test(raw)) throw new Error("invalid baseline version");
  const parts = raw.split(".").map(BigInt);
  if (parts.some(p => p > 18446744073709551615n)) throw new Error("invalid baseline version");
  return parts;
}
function compare(a, b) {
  const x = version(a), y = version(b);
  for (let i = 0; i < 3; i++) if (x[i] !== y[i]) return x[i] < y[i] ? -1 : 1;
  return 0;
}
function key(receiver, method) {
  if ((receiver !== null && (typeof receiver !== "string" || !receiver)) || typeof method !== "string" || !method) throw new Error("invalid baseline mapping key");
  return JSON.stringify([receiver, method]);
}
function signature(row) {
  return JSON.stringify(row.api_methods.map(a => [a.service, a.name]).sort((a, b) => JSON.stringify(a).localeCompare(JSON.stringify(b))));
}
function replay(history) {
  exact(history, ["package", "releases"]);
  if (typeof history.package !== "string" || !history.package || !Array.isArray(history.releases) || !history.releases.length) throw new Error("invalid baseline history");
  const state = new Map();
  let previous;
  for (const release of history.releases) {
    exact(release, ["version", "remove", "upsert"]);
    version(release.version);
    assertAdmitted({ package: history.package, version: release.version });
    if (previous && compare(previous, release.version) >= 0) throw new Error("baseline versions must increase");
    previous = release.version;
    if (!Array.isArray(release.remove) || !Array.isArray(release.upsert)) throw new Error("invalid baseline delta");
    const seen = new Set();
    for (const row of release.remove) {
      if (!Array.isArray(row) || row.length !== 2) throw new Error("invalid baseline removal");
      const k = key(...row);
      if (seen.has(k) || !state.has(k)) throw new Error("duplicate or missing baseline removal");
      seen.add(k); state.delete(k);
    }
    for (const row of release.upsert) {
      exact(row, ["receiver", "method", "api_methods"]);
      const k = key(row.receiver, row.method);
      if (seen.has(k) || !Array.isArray(row.api_methods) || !row.api_methods.length) throw new Error("invalid or conflicting baseline upsert");
      const apis = new Set();
      for (const api of row.api_methods) {
        exact(api, ["service", "name"]);
        if (typeof api.service !== "string" || !api.service || typeof api.name !== "string" || !api.name) throw new Error("invalid baseline API");
        const a = JSON.stringify([api.service, api.name]);
        if (apis.has(a)) throw new Error("duplicate baseline API");
        apis.add(a);
      }
      if (state.has(k) && signature(state.get(k)) === signature(row)) throw new Error("redundant baseline upsert");
      seen.add(k); state.set(k, row);
    }
  }
  return state;
}
export function validateBaseline(data) {
  exact(data, ["schema_version", "provenance", "packages"]);
  if (data.schema_version !== 2 || !data.provenance || typeof data.provenance !== "object" || Array.isArray(data.provenance) || !Array.isArray(data.packages) || !data.packages.length) throw new Error("invalid baseline carrier");
  const names = new Set();
  for (const history of data.packages) {
    if (names.has(history.package)) throw new Error("duplicate baseline package");
    names.add(history.package); replay(history);
  }
  return data;
}
export function extendBaseline(baseline, additions) {
  validateBaseline(baseline); validateBaseline(additions);
  const result = structuredClone(baseline);
  for (const added of additions.packages) {
    const old = result.packages.find(p => p.package === added.package);
    if (!old) { result.packages.push(structuredClone(added)); continue; }
    if (compare(old.releases.at(-1).version, added.releases[0].version) >= 0) throw new Error("baseline mode only appends newer exact versions");
    // Additions start with a full snapshot. Rebase that first delta on the
    // retained last state; subsequent selected deltas remain relative to it.
    const state = replay(old), first = added.releases[0];
    if (first.remove.length) throw new Error("addition must start with a full snapshot");
    const next = new Map(first.upsert.map(row => [key(row.receiver, row.method), row]));
    const remove = [...state.keys()].filter(k => !next.has(k)).map(k => JSON.parse(k))
      .sort((a, b) => String(a[0]).localeCompare(String(b[0])) || a[1].localeCompare(b[1]));
    const upsert = [...next].filter(([k, row]) => !state.has(k) || signature(state.get(k)) !== signature(row)).map(([, row]) => row).sort(compareMappings);
    old.releases.push({ version: first.version, remove, upsert }, ...structuredClone(added.releases.slice(1)));
  }
  result.packages.sort((a, b) => a.package.localeCompare(b.package));
  return validateBaseline(result);
}

export function requireShippedHistories(baseline, shipped) {
  for (const old of shipped.packages) {
    const retained = baseline.packages.find(p => p.package === old.package);
    if (!retained || JSON.stringify(retained.releases.slice(0, old.releases.length)) !== JSON.stringify(old.releases)) throw new Error("baseline must retain every shipped history unchanged");
  }
}

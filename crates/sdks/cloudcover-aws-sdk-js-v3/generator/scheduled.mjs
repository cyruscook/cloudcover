import { createHash } from "node:crypto";
import { releaseHold } from "./admission.mjs";

// A proposal selection, never an authorization or publication decision. The
// caller has already validated the baseline and its complete shipped prefix.
export function scheduledSelection(selected, baseline) {
  const additions = [], deferred = [];
  let retained = 0;
  const histories = new Map(baseline.packages.map(p => [p.package, p.releases]));
  for (const item of selected) {
    const reason = releaseHold(item); // Invalid evidence must not become deferral.
    if (reason) {
      deferred.push({ package: item.package, version: item.version, reason });
      continue;
    }
    const releases = histories.get(item.package);
    if (releases?.some(r => r.version === item.version)) { retained++; continue; }
    if (releases) {
      const last = releases.at(-1).version.split(".").map(BigInt);
      const next = item.version.split(".").map(BigInt);
      const first = next.findIndex((v, i) => v !== last[i]);
      if (first < 0 || next[first] < last[first]) throw new Error(`discovery would insert historical release: ${item.package}@${item.version}`);
    }
    additions.push(item);
  }
  const binding = selected.map(({ package: name, version }) => [name, version]);
  return { additions, report: {
    schema_version: 1,
    kind: "scheduled-proposal-selection",
    selected_sha256: createHash("sha256").update(JSON.stringify(binding)).digest("hex"),
    selected: selected.length, retained, additions: additions.length,
    deferred: deferred.length,
    additions_preview: additions.slice(0, 100).map(({ package: name, version }) => ({ package: name, version })),
    additions_preview_truncated: additions.length > 100,
    // Bound log size; the digest above binds the entire ordered selection.
    deferred_preview: deferred.slice(0, 100),
    deferred_preview_truncated: deferred.length > 100,
  } };
}

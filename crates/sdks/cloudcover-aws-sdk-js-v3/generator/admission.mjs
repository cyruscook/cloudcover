import { readFileSync } from "node:fs";

const policy = JSON.parse(readFileSync(new URL("../release-admission.json", import.meta.url), "utf8"));
function version(raw) {
  if (typeof raw !== "string" || !/^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/.test(raw)) throw new Error("invalid admission version");
  return raw.split(".").map(BigInt);
}
if (policy.schema_version !== 1 || Object.keys(policy).sort().join() !== "holds,schema_version" || !Array.isArray(policy.holds) || policy.holds.length === 0) throw new Error("invalid release admission policy");
const holds = new Map();
for (const h of policy.holds) {
  if (Object.keys(h).sort().join() !== "from_version,package,reason" || typeof h.package !== "string" || !h.package || typeof h.reason !== "string" || !h.reason.trim() || holds.has(h.package)) throw new Error("invalid release admission hold");
  holds.set(h.package, { floor: version(h.from_version), reason: h.reason });
}
export function assertAdmitted(item) {
  const hold = holds.get(item.package);
  if (!hold) return;
  const current = version(item.version);
  let comparison = 0;
  for (let i = 0; i < 3 && comparison === 0; i++) comparison = current[i] < hold.floor[i] ? -1 : current[i] > hold.floor[i] ? 1 : 0;
  if (comparison >= 0) throw new Error(`SDK release admission blocked: ${item.package}@${item.version}: ${hold.reason}`);
}

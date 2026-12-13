import type { ApiCatalog, TerraformRow } from "../lib/catalog";
import {
  type Entry, type Lifecycle, type Mapping, LIFECYCLES,
  mappingPermissionIds, mappingSelection,
} from "../lib/mappings";

function node<K extends keyof HTMLElementTagNameMap>(tag: K, text = "", className = ""): HTMLElementTagNameMap[K] {
  const result = document.createElement(tag);
  result.textContent = text;
  result.className = className;
  return result;
}

function icon(path: string): SVGSVGElement {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("fill", "none");
  svg.setAttribute("stroke", "currentColor");
  svg.setAttribute("stroke-width", "1.6");
  svg.setAttribute("stroke-linecap", "round");
  svg.setAttribute("stroke-linejoin", "round");
  svg.setAttribute("aria-hidden", "true");
  const shape = document.createElementNS(svg.namespaceURI, "path");
  shape.setAttribute("d", path);
  svg.append(shape);
  return svg;
}

function count(amount: number, singular: string): string {
  return `${amount.toLocaleString()} ${singular}${amount === 1 ? "" : "s"}`;
}

function stepLabel(step: Lifecycle): string { return step[0].toUpperCase() + step.slice(1); }

export function mappingTable(
  catalog: ApiCatalog,
  mappings: Mapping[],
  rows: TerraformRow[] | undefined,
  link: (item: Entry) => HTMLElement,
): HTMLElement {
  const terraform = rows !== undefined;
  const section = node("section", "", "mapping-panel");
  section.setAttribute("aria-labelledby", "mapping-title");
  const header = node("div", "", "mapping-header");
  const heading = node("div");
  const title = node("h2", "API & IAM mappings");
  title.id = "mapping-title";
  const total = node("p", `${count(mappings.length, "API action")} · ${count(mappingPermissionIds(mappings).length, "IAM permission")}`, "mapping-summary");
  heading.append(title, total);
  const copy = node("button", "", "copy-permissions");
  copy.type = "button";
  const copyLabel = node("span", "Copy action names");
  copy.append(icon("M9 9h11v11H9z M15 5V3H3v12h2"), copyLabel);
  copy.title = "Copy indexed IAM action names as reference evidence, one per line; not a generated policy";
  copy.setAttribute("aria-describedby", "permission-evidence-note");
  header.append(heading, copy);
  section.append(header);
  section.append(node("p", "Review status unknown means that request-specific authorization has not been reviewed. Absence of a recorded blocker does not approve these permissions or the catalog.", "fas-note"));

  let lifecycle: Lifecycle | undefined;
  const filters = node("div", "", "lifecycle-filters");
  const buttons = new Map<Lifecycle | undefined, HTMLButtonElement>();
  if (terraform) {
    filters.setAttribute("role", "group");
    filters.setAttribute("aria-label", "Filter by resource lifecycle");
    for (const step of [undefined, ...LIFECYCLES]) {
      const label = step ? stepLabel(step) : "All steps";
      const amount = step ? mappings.filter(mapping => mapping.lifecycles.includes(step)).length : mappings.length;
      const button = node("button", "", "lifecycle-filter");
      button.type = "button";
      button.setAttribute("aria-pressed", String(step === lifecycle));
      button.setAttribute("aria-controls", "mapping-table");
      button.setAttribute("aria-label", `${label}, ${count(amount, "API action")}`);
      button.append(node("span", label), node("span", String(amount), "filter-count"));
      button.addEventListener("click", () => {
        lifecycle = step;
        for (const [key, control] of buttons) control.setAttribute("aria-pressed", String(key === step));
        render();
      });
      buttons.set(step, button);
      filters.append(button);
    }
    section.append(filters);
  }

  const toolbar = node("div", "", "mapping-toolbar");
  const search = node("div", "", "mapping-search");
  const label = node("label", "Filter API actions or IAM permissions", "sr-only");
  label.htmlFor = "mapping-filter";
  const input = node("input");
  input.id = "mapping-filter";
  input.type = "search";
  input.placeholder = "Filter actions or permissions…";
  input.autocomplete = "off";
  input.setAttribute("aria-controls", "mapping-table");
  const clear = node("button", "", "clear-mapping-filter");
  clear.type = "button";
  clear.setAttribute("aria-label", "Clear mapping filter");
  clear.append(icon("m6 6 12 12 M6 18 18 6"));
  clear.hidden = true;
  clear.addEventListener("click", () => { input.value = ""; render(); input.focus(); });
  input.addEventListener("input", render);
  search.append(label, icon("M21 21l-5-5 M18 10a8 8 0 1 1-16 0 8 8 0 0 1 16 0"), input, clear);
  const results = node("p", "", "mapping-results");
  results.setAttribute("role", "status");
  toolbar.append(search, results);
  const authorizationNotice = node("p", "", "mapping-warning");
  authorizationNotice.setAttribute("role", "status");
  section.append(toolbar, authorizationNotice);

  const scroll = node("div", "", "mapping-scroll");
  scroll.setAttribute("role", "region");
  scroll.setAttribute("aria-label", "API and IAM mapping table");
  scroll.tabIndex = 0;
  const table = node("table", "", `mapping-table${terraform ? " resource-table" : ""}`);
  table.id = "mapping-table";
  section.append(node("p", "FAS permissions are possible requirements based on request options and resource configuration. Copied action names omit policy conditions; review the AWS sources and scope each grant to the relevant resource.", "fas-note"));
  table.append(node("caption", `Each API action is grouped with its indexed IAM permissions.${terraform ? " Lifecycle steps indicate where Terraform uses the action." : ""}`, "sr-only"));
  const columns = node("colgroup");
  columns.append(node("col", "", "action-column"), node("col", "", "permission-column"));
  if (terraform) columns.append(node("col", "", "lifecycle-column"));
  table.append(columns);
  const tableHeader = node("thead");
  const headerRow = node("tr");
  for (const [name, kind] of [["API action", "api"], ["IAM permission", "iam"], ...(terraform ? [["Lifecycle", "terraform"]] : [])]) {
    const cell = node("th");
    cell.scope = "col";
    if (kind === "terraform") cell.classList.add("lifecycle-heading");
    const marker = node("span", "", "column-marker");
    marker.dataset.kind = kind;
    cell.append(marker, name);
    headerRow.append(cell);
  }
  tableHeader.append(headerRow);
  table.append(tableHeader);
  scroll.append(table);
  const empty = node("div", "", "mapping-empty");
  empty.hidden = true;
  const emptyTitle = node("h3");
  const emptyDescription = node("p");
  const reset = node("button", "Reset filters", "reset-mapping-filter");
  reset.type = "button";
  reset.addEventListener("click", () => {
    lifecycle = undefined;
    input.value = "";
    for (const [key, control] of buttons) control.setAttribute("aria-pressed", String(key === undefined));
    render();
    input.focus();
  });
  empty.append(emptyTitle, emptyDescription, reset);
  section.append(scroll, empty);

  const footer = node("div", "", "mapping-footer");
  footer.append(icon("M12 11v6 M12 7h.01 M22 12a10 10 0 1 1-20 0 10 10 0 0 1 20 0"), node("p", "Indexed IAM relationships are reference evidence. Request parameters, resources and conditions determine which permissions apply."));
  section.append(footer);
  const copyFeedback = node("p", "", "sr-only");
  copyFeedback.setAttribute("role", "status");
  section.append(copyFeedback);
  let copyableIds: number[] = [];
  let copyAttempt = 0;
  copy.addEventListener("click", async () => {
    if (!copyableIds.length) return;
    const attempt = ++copyAttempt;
    const permissions = copyableIds.map(id => catalog.iamPermissions[id]);
    try {
      await navigator.clipboard.writeText(permissions.join("\n"));
      if (attempt !== copyAttempt) return;
      copyLabel.textContent = "Copied";
      copyFeedback.textContent = `${count(permissions.length, "IAM action name")} copied to clipboard.`;
    } catch {
      if (attempt !== copyAttempt) return;
      copyLabel.textContent = "Copy unavailable";
      copyFeedback.textContent = "Could not access the clipboard. Select and copy the action names from the table.";
    }
  });

  function render(): void {
    copyAttempt++;
    copyLabel.textContent = "Copy action names";
    copyFeedback.textContent = "";
    clear.hidden = input.value.length === 0;
    const { visible, permissionIds, missing, resolved, canCopy } = mappingSelection(
      mappings, catalog, rows, input.value, lifecycle,
    );
    const permissionCount = permissionIds.length;
    authorizationNotice.hidden = resolved;
    authorizationNotice.textContent = resolved ? "" : missing.length
      ? `Copying disabled. These provider calls have no mapping: ${missing.join(", ")}.`
      : "Policy generation is blocked or authorization coverage is unresolved for one or more operations. The reference evidence below cannot be copied as a complete permission list.";
    copyableIds = canCopy ? permissionIds : [];
    copy.disabled = !canCopy;
    copy.setAttribute("aria-label", `Copy action names (${count(permissionCount, "IAM action name")}) from the filtered mappings`);
    results.textContent = `${count(visible.length, "action")} · ${count(permissionCount, "permission")}`;
    table.querySelectorAll("tbody").forEach(body => body.remove());
    for (const mapping of visible) {
      const method = catalog.apiMethods[mapping.apiMethodId];
      const body = node("tbody");
      const permissionIds: (number | undefined)[] = mapping.permissionIds.length ? mapping.permissionIds : [undefined];
      for (const [position, id] of permissionIds.entries()) {
        const row = node("tr");
        if (position === 0) {
          const action = node("th", "", "action-cell");
          action.scope = "rowgroup";
          action.rowSpan = permissionIds.length;
          const context = node("div", "", "action-context");
          context.append(link({ kind: "api", id: mapping.apiMethodId, label: method.canonical, normalized: method.canonical.toLowerCase() }));
          const status = method.policyStatus;
          context.append(node("small", status.state === "blocked" ? "Policy generation blocked" : "Review status unknown", "fas-coverage"));
          if (status.message) {
            const details = node("details", "", "fas-details");
            details.append(node("summary", status.state === "blocked" ? "Why policy generation is blocked" : "Reference diagnostic"));
            details.append(node("p", status.message));
            if (status.source) {
              const source = node("a", "Diagnostic source");
              source.href = status.source;
              source.target = "_blank";
              source.rel = "noopener noreferrer";
              details.append(source);
            }
            context.append(details);
          }
          if (terraform) {
            const steps = node("div", "", "mobile-lifecycle lifecycle-tags");
            for (const step of mapping.lifecycles) steps.append(node("span", stepLabel(step), "lifecycle-tag"));
            context.append(steps);
          }
          const coverage = method.fas?.coverage ?? "unknown";
          if (method.authorizationCoverage === "unresolved") {
            context.append(node("small", "Caller IAM authorization unresolved", "fas-coverage"));
          }
          context.append(node("small", coverage === "unknown"
            ? "FAS coverage unknown"
            : coverage === "reviewed_no_dependencies"
              ? "No caller FAS dependency found in review"
              : "Includes possible FAS requirements", "fas-coverage"));
          action.append(context);
          row.append(action);
        }
        const permission = node("td", "", "permission-cell");
        if (id === undefined) permission.append(node("span", method.authorizationCoverage === "not_required"
          ? "No caller IAM permission required" : "Authorization unresolved", "unmapped-permission"));
        else {
          const name = catalog.iamPermissions[id];
          permission.append(link({ kind: "iam", id, label: name, normalized: name.toLowerCase() }));
          const dependencies = method.fas?.dependencies.filter(dependency => dependency.permissions.includes(name)) ?? [];
          if (dependencies.length) {
            const details = node("details", "", "fas-details");
            details.append(node("summary", "Possible FAS requirement"));
            for (const dependency of dependencies) {
              details.append(node("p", `${dependency.applicability} Resource: ${dependency.resourceRole}.`));
              if (dependency.viaService) details.append(node("p", `kms:ViaService = ${dependency.viaService}`));
              for (const parentId of dependency.path.slice(0, -1)) {
                const parent = method.fas?.dependencies.find(value => value.ruleId === parentId);
                if (parent) details.append(node("p", `Through ${parent.resourceRole}: ${parent.applicability}`));
              }
              for (const source of dependency.sources) {
                const citation = node("a", "AWS documentation");
                citation.href = source.url;
                citation.target = "_blank";
                citation.rel = "noopener noreferrer";
                citation.title = source.evidence;
                details.append(citation);
              }
            }
            permission.append(details);
          }
        }
        row.append(permission);
        if (terraform && position === 0) {
          const steps = node("td", "", "lifecycle-cell");
          steps.rowSpan = permissionIds.length;
          const list = node("div", "", "lifecycle-tags");
          for (const step of mapping.lifecycles) {
            const tag = node("span", stepLabel(step), "lifecycle-tag");
            list.append(tag);
          }
          steps.append(list);
          row.append(steps);
        }
        body.append(row);
      }
      table.append(body);
    }
    empty.hidden = visible.length > 0;
    if (!visible.length) {
      const filtered = Boolean(input.value.trim() || lifecycle);
      if (missing.length) {
        emptyTitle.textContent = "Incomplete provider mapping";
        emptyDescription.textContent = "Missing mappings do not mean that no permissions are needed.";
      } else {
        emptyTitle.textContent = filtered ? "No matching mappings" : "No API actions indexed";
        emptyDescription.textContent = filtered ? "Try another action or permission, or reset the filters." : "This catalog has no known API actions for this selection.";
      }
      reset.hidden = !filtered;
    }
  }
  render();
  return section;
}

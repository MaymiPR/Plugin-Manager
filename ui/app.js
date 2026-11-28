// Plugin Manager UI. Plain JS, no build step: Tauri serves this folder as-is.
"use strict";

const T = window.__TAURI__;
const invoke = T.core.invoke;
const listen = T.event.listen;

const $ = (sel) => document.querySelector(sel);
const $$ = (sel) => Array.from(document.querySelectorAll(sel));
const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));

const FORMAT_LABEL = { au: "AU", vst3: "VST3", vst2: "VST2", aax: "AAX" };
const VENDOR_NAME = { ample: "Ample Sound", sonnox: "Sonnox" };
const DEFAULT_LIB_ROOT = "/Users/Shared/Ample Sound Libraries";

const state = {
  overview: null,
  settings: null,
  tab: "ample",
  selected: { ample: new Set(), sonnox: new Set() },
  filter: { ample: "all", sonnox: "all" },
  search: { ample: "", sonnox: "" },
  installing: false,
  installVendor: null,
  expanded: { ample: new Set(), sonnox: new Set() },
  lastClicked: { ample: null, sonnox: null },
  phaseText: "",
  sizes: {},       // installed path -> bytes
  remote: {},      // download url -> bytes
};

// ---------- helpers ----------

function toast(msg, isError = false) {
  const t = $("#toast");
  t.textContent = msg;
  t.classList.toggle("error", isError);
  t.classList.remove("hidden");
  clearTimeout(toast._t);
  toast._t = setTimeout(() => t.classList.add("hidden"), isError ? 8000 : 3500);
}

async function call(cmd, args) {
  try {
    return await invoke(cmd, args);
  } catch (e) {
    toast(String(e), true);
    throw e;
  }
}

async function dialogOpen(opts) {
  if (T.dialog && T.dialog.open) return T.dialog.open(opts);
  return invoke("plugin:dialog|open", { options: opts });
}
const pickFolder = (title) => dialogOpen({ directory: true, multiple: false, title });
const pickFile = (title) =>
  dialogOpen({ directory: false, multiple: false, title, filters: [{ name: "Web page", extensions: ["html", "htm"] }] });

async function askUser(message, title) {
  if (T.dialog && T.dialog.ask) return T.dialog.ask(message, { title, kind: "warning" });
  return invoke("plugin:dialog|ask", { message, title, kind: "warning" });
}

function reveal(path) {
  if (T.opener && T.opener.revealItemInDir) return T.opener.revealItemInDir(path);
  return invoke("plugin:opener|reveal_item_in_dir", { paths: [path] });
}
function openUrl(url) {
  if (T.opener && T.opener.openUrl) return T.opener.openUrl(url);
  return invoke("plugin:opener|open_url", { url });
}

function fmtBytes(n) {
  if (n == null) return "";
  const u = ["B", "KB", "MB", "GB"];
  let i = 0;
  while (n >= 1024 && i < u.length - 1) { n /= 1024; i++; }
  return `${n.toFixed(i >= 2 ? 1 : 0)} ${u[i]}`;
}

function installedBytes(p) {
  let total = 0, any = false;
  const paths = p.installed.map((i) => i.path);
  if (p.library_path && !["missing", "not_installed"].includes(p.library_state ?? "not_installed")) paths.push(p.library_path);
  for (const x of paths) if (state.sizes[x] != null) { total += state.sizes[x]; any = true; }
  return any ? total : null;
}

function sizeCell(p) {
  const inst = installedBytes(p);
  const lines = [];
  if (inst != null) lines.push(`<div class="size" title="On this Mac">${fmtBytes(inst)}</div>`);
  const dl = (p.plugin_url ? state.remote[p.plugin_url] ?? 0 : 0) + (p.library_url ? state.remote[p.library_url] ?? 0 : 0);
  if (dl) lines.push(`<div class="sub size" title="Download size: plugin + library">Download ${fmtBytes(dl)}</div>`);
  return lines.join("") || '<span class="muted">-</span>';
}

/// Measure installed sizes and ask for download sizes, then redraw.
async function loadSizes() {
  const paths = new Set();
  for (const v of ["ample", "sonnox"]) {
    for (const p of products(v)) {
      p.installed.forEach((i) => paths.add(i.path));
      if (p.library_path && p.library_state && !["missing", "not_installed"].includes(p.library_state)) paths.add(p.library_path);
    }
  }
  const urls = new Set();
  for (const p of products("ample")) {
    if (p.plugin_url) urls.add(p.plugin_url);
    if (p.library_url) urls.add(p.library_url);
  }
  const [sizes, remote] = await Promise.all([
    invoke("measure_sizes", { paths: [...paths] }).catch(() => ({})),
    invoke("remote_sizes", { urls: [...urls] }).catch(() => ({})),
  ]);
  Object.assign(state.sizes, sizes);
  Object.assign(state.remote, remote);
  renderAmple();
  renderSonnox();
}

/// "6/18/2026" or "2026-06-18" -> "Jun 18, 2026"
function shortDate(s) {
  if (!s) return "";
  const m = s.match(/^(\d{1,2})\/(\d{1,2})\/(\d{4})$/);
  const d = m ? new Date(+m[3], +m[1] - 1, +m[2]) : new Date(s + "T00:00:00");
  return isNaN(d) ? s : d.toLocaleDateString(undefined, { month: "short", day: "numeric", year: "numeric" });
}

function when(iso) {
  if (!iso) return "never";
  return new Date(iso).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
}

function shortPath(p) {
  if (!p) return "";
  const m = p.match(/^\/Volumes\/([^/]+)/);
  const tail = p.split("/").slice(-2).join("/");
  return m ? `${m[1]} drive · ${tail}` : tail;
}

const products = (vendor) => state.overview?.[vendor]?.products ?? [];
const findProduct = (vendor, key) =>
  products(vendor).find((p) => (vendor === "ample" ? p.code : p.id) === key);
const keyOf = (vendor, p) => (vendor === "ample" ? p.code : p.id);

// ---------- remembered view ----------

function loadPrefs() {
  try {
    const p = JSON.parse(localStorage.getItem("pm-view") || "{}");
    if (p.tab) state.tab = p.tab;
    if (p.filter) Object.assign(state.filter, p.filter);
  } catch (_) { /* storage unavailable: use defaults */ }
}
function savePrefs() {
  try {
    localStorage.setItem("pm-view", JSON.stringify({ tab: state.tab, filter: state.filter }));
  } catch (_) { /* ignore */ }
}

function relTime(iso) {
  if (!iso) return "never";
  const s = (Date.now() - new Date(iso).getTime()) / 1000;
  if (s < 60) return "just now";
  if (s < 3600) return `${Math.round(s / 60)} min ago`;
  if (s < 86400) return `${Math.round(s / 3600)} h ago`;
  return when(iso);
}

// ---------- tabs ----------

function setTab(tab) {
  state.tab = tab;
  savePrefs();
  $$(".tab").forEach((x) => x.classList.toggle("active", x.dataset.tab === tab));
  $("#tab-ample").classList.toggle("hidden", tab !== "ample");
  $("#tab-sonnox").classList.toggle("hidden", tab !== "sonnox");
  updateInstallBar();
}
$$(".tab").forEach((b) => b.addEventListener("click", () => setTab(b.dataset.tab)));

// ---------- data ----------

async function refreshOverview() {
  state.overview = await call("get_overview");
  renderAmple();
  renderSonnox();
  updateCounts();
  loadSizes();
}

function updateCounts() {
  for (const v of ["ample", "sonnox"]) {
    const n = products(v).filter((p) => p.needs_action).length;
    $(`#count-${v}`).textContent = n ? String(n) : "";
  }
}

const PLUGIN_BADGE = {
  not_installed: ["none", "Not installed"],
  up_to_date: ["ok", "Up to date"],
  update_available: ["warn", "Update available"],
  missing_formats: ["info", "Missing formats"],
};
const LIB_BADGE = {
  not_installed: ["none", "Not installed"],
  up_to_date: ["ok", "Up to date"],
  update_available: ["warn", "New library"],
  installed_unknown_build: ["ok", "Installed"],
  missing: ["bad", "Folder missing"],
  found_not_linked: ["info", "Found, not linked"],
};

function matchesState(f, p) {
  switch (f) {
    case "action": return p.needs_action;
    case "installed": return p.plugin_state !== "not_installed";
    case "missing": return p.plugin_state === "not_installed";
    default: return true;
  }
}

const CHIP_LABEL = { all: "All", action: "Needs action", installed: "Installed", missing: "Not installed" };
function updateChips(vendor) {
  const list = products(vendor);
  $$(`.filters[data-vendor="${vendor}"] .chip`).forEach((c) => {
    const f = c.dataset.filter;
    const n = list.filter((p) => matchesState(f, p)).length;
    c.innerHTML = `${CHIP_LABEL[f]} <span class="chip-n">${n}</span>`;
    c.classList.toggle("active", state.filter[vendor] === f);
  });
}

function matchesFilter(vendor, p) {
  const q = state.search[vendor];
  if (q && !`${p.name} ${p.code ?? ""}`.toLowerCase().includes(q)) return false;
  switch (state.filter[vendor]) {
    case "action": return p.needs_action;
    case "installed": return p.plugin_state !== "not_installed";
    case "missing": return p.plugin_state === "not_installed";
    default: return true;
  }
}

const normVer = (v) => (v || "").replace(/\b0+(\d)/g, "$1");

/// One chip per format. Variants (e.g. SuprEsser, SuprEsser LL, SuprEsser HR)
/// share a chip with a count; the tooltip lists each file.
function formatChips(p) {
  const byFormat = new Map();
  for (const i of p.installed) {
    if (!byFormat.has(i.format)) byFormat.set(i.format, []);
    byFormat.get(i.format).push(i);
  }
  const chips = [...byFormat.entries()]
    .map(([fmt, list]) => {
      const versions = list.map((i) => i.version).filter(Boolean);
      const oldest = versions.sort((a, b) => normVer(a).localeCompare(normVer(b), undefined, { numeric: true }))[0];
      const old = p.latest_version && oldest && normVer(oldest) !== normVer(p.latest_version);
      const count = list.length > 1 ? ` ×${list.length}` : "";
      const title = list.map((i) => `${i.path} (${i.version ?? "?"})`).join("\n");
      return `<span class="fmt${old ? " old" : ""}" title="${esc(title)}">${FORMAT_LABEL[fmt]} ${esc(oldest ?? "?")}${count}</span>`;
    })
    .join("");
  const missing = p.missing_formats.length
    ? ` <span class="muted">(no ${p.missing_formats.map((f) => FORMAT_LABEL[f]).join(", ")})</span>`
    : "";
  return (chips || '<span class="muted">-</span>') + missing;
}

function chevron(vendor, key) {
  const open = state.expanded[vendor].has(key);
  return `<button class="chev${open ? " open" : ""}" data-act="expand" data-vendor="${vendor}" data-key="${esc(key)}" aria-label="${open ? "Hide" : "Show"} details" aria-expanded="${open}"></button>`;
}

function componentName(path) {
  return path.split("/").pop().replace(/\.(component|vst3|vst|aaxplugin)$/i, "");
}

/// The expanded view: every installed file with its version and size.
function detailRow(p, cols, vendor) {
  const latest = p.latest_version;
  const items = p.installed
    .slice()
    .sort((a, b) => componentName(a.path).localeCompare(componentName(b.path)) || a.format.localeCompare(b.format))
    .map((i) => {
      const old = latest && i.version && normVer(i.version) !== normVer(latest);
      const size = state.sizes[i.path] != null ? fmtBytes(state.sizes[i.path]) : "";
      return `<div class="drow">
        <span class="dname" title="${esc(i.path)}">${esc(componentName(i.path))}</span>
        <span class="fmt">${FORMAT_LABEL[i.format]}</span>
        <span class="dver ${old ? "warn" : ""}">${esc(i.version ?? "?")}${old ? ` → ${esc(latest)}` : ""}</span>
        <span class="dsize">${size}</span>
        <span class="dpath" title="${esc(i.path)}">${esc(i.path.replace(/\/[^/]+$/, ""))}</span>
        <button class="linkish" data-act="reveal" data-path="${esc(i.path)}">Show</button>
      </div>`;
    });
  if (vendor === "ample") {
    for (const lib of p.library_found.length ? p.library_found : p.library_path ? [p.library_path] : []) {
      const size = state.sizes[lib] != null ? fmtBytes(state.sizes[lib]) : "";
      items.push(`<div class="drow">
        <span class="dname" title="${esc(lib)}">${esc(lib.split("/").pop())}</span>
        <span class="fmt lib">Library</span>
        <span class="dver">${esc(p.library_version ? "v" + p.library_version : p.sample_version ? "sample " + p.sample_version : "")}</span>
        <span class="dsize">${size}</span>
        <span class="dpath" title="${esc(lib)}">${esc(lib.replace(/\/[^/]+$/, ""))}</span>
        <button class="linkish" data-act="reveal" data-path="${esc(lib)}">Show</button>
      </div>`);
    }
  }
  const body = items.length ? items.join("") : '<div class="muted">Nothing installed.</div>';
  const extra = vendor === "sonnox" && p.release_notes
    ? `<div class="dfoot"><button class="linkish" data-act="url" data-url="${esc(p.release_notes)}">Release notes</button>${p.unknown ? "" : `<button class="linkish" data-act="from-file" data-key="${esc(p.id)}">Install from file</button>`}</div>`
    : "";
  return `<tr class="detail"><td></td><td colspan="${cols - 1}">${body}${extra}</td></tr>`;
}

function libraryCell(p) {
  let [lc, lt] = LIB_BADGE[p.library_state];
  if (p.library_state === "found_not_linked" && p.plugin_state === "not_installed") [lc, lt] = ["ok", "On drive"];
  const lines = [];
  const ver = p.library_version ? `v${p.library_version}` : p.sample_version ? `sample version ${p.sample_version}` : "";
  const where = p.library_path ? shortPath(p.library_path) : "";
  const sub = [ver, where].filter(Boolean).join(" · ");
  if (sub) lines.push(`<div class="sub" title="${esc(p.library_path ?? "")}">${esc(sub)}</div>`);
  if (p.library_state === "missing") {
    lines.push(`<div class="sub bad">Drive not connected, or the app needs access: System Settings &gt; Privacy &amp; Security &gt; Files and Folders.</div>`);
  }
  if (p.library_found.length > 1) {
    lines.push(`<div class="sub">${p.library_found.length} copies found</div>`);
  }
  const acts = [];
  if (p.library_state === "found_not_linked" && p.plugin_state !== "not_installed") {
    acts.push(`<button class="linkish" data-act="link" data-code="${esc(p.code)}" data-path="${esc(p.library_path)}">Link</button>`);
  }
  if (p.library_state === "installed_unknown_build" && p.library_build) {
    acts.push(`<button class="linkish" data-act="mark" data-code="${esc(p.code)}" title="Installed before this app. Mark it as the latest so it is not flagged.">mark current</button>`);
  }
  if (p.library_path && p.library_state !== "missing") {
    acts.push(`<span class="row-acts"><button class="linkish" data-act="reveal" data-path="${esc(p.library_path)}" title="Show in Finder">Show</button></span>`);
  }
  return `<span class="badge ${lc}">${lt}</span>${acts.join("")}${lines.join("")}`;
}

function renderAmple() {
  const a = state.overview?.ample;
  const signedIn = !!(a && a.products.length);
  $("#ample-empty").classList.toggle("hidden", signedIn);
  $("#ample-content").classList.toggle("hidden", !signedIn);
  $("#ample-signout").classList.toggle("hidden", !signedIn);
  $("#ample-signin").classList.toggle("hidden", signedIn);
  $("#ample-info").textContent = signedIn
    ? `${a.signed_in_as ?? "?"} · checked ${relTime(a.fetched_at)}`
    : "Not signed in";
  const blocked = a?.blocked ?? [];
  $("#ample-blocked").classList.toggle("hidden", blocked.length === 0);
  $("#ample-blocked").innerHTML = blocked.length
    ? `<strong>Can't read ${blocked.map((b) => esc(b)).join(", ")}.</strong> macOS is blocking Plugin Manager from this drive, so libraries on it can't be found or removed. <button class="linkish" data-act="drives">Fix drive access</button>`
    : "";
  if (!signedIn) { updateInstallBar(); return; }

  const rows = [];
  let lastFamily = null;
  for (const p of a.products.filter((p) => matchesFilter("ample", p))) {
    if (p.family_label !== lastFamily) {
      lastFamily = p.family_label;
      rows.push(`<tr class="group"><td colspan="8">${esc(lastFamily)}</td></tr>`);
    }
    const [pc, pt] = PLUGIN_BADGE[p.plugin_state];
    const selA = state.selected.ample.has(p.code);
    rows.push(`
      <tr class="prow${selA ? " selected" : ""}" data-row="ample" data-key="${esc(p.code)}">
        <td class="sel"><input type="checkbox" data-sel="ample" data-key="${esc(p.code)}" ${selA ? "checked" : ""} ${p.owned ? "" : "disabled"}></td>
        <td>${chevron("ample", p.code)}<span class="name">${esc(p.name)}</span><span class="code">${esc(p.code)}</span></td>
        <td>${formatChips(p)}</td>
        <td>${esc(p.latest_version ?? "-")}</td>
        <td><span class="badge ${pc}">${pt}</span></td>
        <td>${libraryCell(p)}</td>
        <td>${sizeCell(p)}</td>
        <td class="muted nowrap">${esc(shortDate(p.updated_on))}</td>
      </tr>`);
    if (state.expanded.ample.has(p.code)) rows.push(detailRow(p, 8, "ample"));
  }
  updateChips("ample");
  $("#ample-rows").innerHTML = rows.join("") || `<tr><td colspan="8" class="empty-row">${state.search.ample ? `No instruments match “${esc(state.search.ample)}”.` : "Nothing here."}</td></tr>`;

  const n = a.products.length;
  const needs = a.products.filter((p) => p.needs_action).length;
  const installed = a.products.filter((p) => p.plugin_state !== "not_installed").length;
  const libs = a.products.filter((p) => !["not_installed", "missing"].includes(p.library_state)).length;
  $("#ample-summary").textContent = `${installed}/${n} installed · ${libs} libraries${needs ? ` · ${needs} need action` : ""}`;
  updateInstallBar();
}

function renderSonnox() {
  const s = state.overview?.sonnox;
  const list = s?.products ?? [];
  $("#sonnox-info").textContent = s?.fetched_at
    ? `Checked ${relTime(s.fetched_at)} · licences in iLok License Manager`
    : "Click Check for updates to load the Sonnox installer list.";
  const rows = list
    .filter((p) => matchesFilter("sonnox", p))
    .map((p) => {
      const [pc, pt] = p.unknown ? ["none", "Unrecognised"] : PLUGIN_BADGE[p.plugin_state];
      const tags = [
        p.legacy ? `<span class="tag">${esc(p.legacy_notes || "Legacy")}</span>` : "",
        p.has_dsp ? `<span class="tag">HDX</span>` : "",
      ].join("");
      const notes = p.release_notes ? `<button class="linkish" data-act="url" data-url="${esc(p.release_notes)}">Release notes</button>` : "";
      const fromFile = p.unknown ? "" : `<button class="linkish" data-act="from-file" data-key="${esc(p.id)}" title="Install an installer you downloaded yourself">Install from file</button>`;
      const assign = p.unknown
        ? `<select class="assign" data-name="${esc(p.name)}" title="Which Sonnox product is this part of?"><option value="">Part of…</option>${list
            .filter((x) => !x.unknown)
            .map((x) => `<option value="${esc(x.id)}">${esc(x.name)}</option>`)
            .join("")}</select>`
        : "";
      const selS = state.selected.sonnox.has(p.id);
      const row = `
      <tr class="prow${selS ? " selected" : ""}" data-row="sonnox" data-key="${esc(p.id)}">
        <td class="sel"><input type="checkbox" data-sel="sonnox" data-key="${esc(p.id)}" ${selS ? "checked" : ""} ${p.unknown ? "disabled" : ""}></td>
        <td>${chevron("sonnox", p.id)}<span class="name">${esc(p.name)}</span>${tags}</td>
        <td>${formatChips(p)}</td>
        <td>${esc(p.latest_version ?? "-")}</td>
        <td><span class="badge ${pc}">${pt}</span>${assign}<span class="row-acts">${notes}${fromFile}</span></td>
        <td>${sizeCell(p)}</td>
        <td class="muted nowrap">${esc(shortDate(p.updated_on))}</td>
      </tr>`;
      return state.expanded.sonnox.has(p.id) ? row + detailRow(p, 7, "sonnox") : row;
    });
  updateChips("sonnox");
  $("#sonnox-rows").innerHTML =
    rows.join("") || `<tr><td colspan="7" class="empty-row">${!list.length ? "No Sonnox data yet. Click Check for updates." : state.search.sonnox ? `No plugins match “${esc(state.search.sonnox)}”.` : "Nothing here."}</td></tr>`;
  const installed = list.filter((p) => p.plugin_state !== "not_installed").length;
  const needs = list.filter((p) => p.needs_action).length;
  $("#sonnox-summary").textContent = list.length ? `${installed}/${list.length} installed${needs ? ` · ${needs} need action` : ""}` : "";
  updateInstallBar();
}

// ---------- table actions ----------

document.addEventListener("change", async (e) => {
  if (e.target.classList.contains("assign")) {
    const product = e.target.value;
    if (!product) return;
    await call("sonnox_assign", { name: e.target.dataset.name, product });
    toast(`${e.target.dataset.name} is now listed under ${findProduct("sonnox", product)?.name ?? product}.`);
    await refreshOverview();
    return;
  }
  const v = e.target.dataset.sel;
  if (v) {
    const k = e.target.dataset.key;
    e.target.checked ? state.selected[v].add(k) : state.selected[v].delete(k);
    state.lastClicked[v] = k;
    e.target.closest("tr")?.classList.toggle("selected", e.target.checked);
    updateInstallBar();
  }
  if (e.target.classList.contains("select-all")) {
    const vendor = e.target.dataset.vendor;
    for (const p of products(vendor).filter((p) => matchesFilter(vendor, p))) {
      const ok = vendor === "ample" ? p.owned : !p.unknown;
      if (!ok) continue;
      e.target.checked ? state.selected[vendor].add(keyOf(vendor, p)) : state.selected[vendor].delete(keyOf(vendor, p));
    }
    vendor === "ample" ? renderAmple() : renderSonnox();
  }
});

document.addEventListener("click", async (e) => {
  const b = e.target.closest("[data-act]");
  if (!b) return;
  const act = b.dataset.act;
  try {
    if (act === "link") {
      await call("ample_link_library", { code: b.dataset.code, path: b.dataset.path });
      toast("Library linked. The plugin will load it from there.");
      await refreshOverview();
    } else if (act === "mark") {
      await call("ample_mark_library_current", { code: b.dataset.code });
      await refreshOverview();
    } else if (act === "reveal") {
      await reveal(b.dataset.path);
    } else if (act === "url") {
      await openUrl(b.dataset.url);
    } else if (act === "expand") {
      const v = b.dataset.vendor, k = b.dataset.key;
      state.expanded[v].has(k) ? state.expanded[v].delete(k) : state.expanded[v].add(k);
      v === "ample" ? renderAmple() : renderSonnox();
    } else if (act === "drives") {
      openDrives();
    } else if (act === "from-file") {
      const path = await dialogOpen({
        directory: false, multiple: false, title: "Choose a Sonnox installer (.zip, .pkg or .dmg)",
        filters: [{ name: "Installer", extensions: ["zip", "pkg", "dmg"] }],
      });
      if (path) startInstall("sonnox", [b.dataset.key], true, false, { [b.dataset.key]: path });
    }
  } catch (_) { /* toast shown */ }
});

/// Click anywhere on a row to select it; Shift-click selects a range.
document.addEventListener("click", (e) => {
  const tr = e.target.closest("tr.prow");
  if (!tr || e.target.closest("button, a, input, select, label")) return;
  const v = tr.dataset.row, k = tr.dataset.key;
  const box = tr.querySelector("input[data-sel]");
  if (!box || box.disabled) return;
  const visible = $$(`tr.prow[data-row="${v}"]`).filter((r) => !r.querySelector("input[data-sel]").disabled).map((r) => r.dataset.key);
  const on = !state.selected[v].has(k);
  if (e.shiftKey && state.lastClicked[v] && visible.includes(state.lastClicked[v])) {
    const [a, b] = [visible.indexOf(state.lastClicked[v]), visible.indexOf(k)].sort((x, y) => x - y);
    visible.slice(a, b + 1).forEach((key) => (on ? state.selected[v].add(key) : state.selected[v].delete(key)));
  } else {
    on ? state.selected[v].add(k) : state.selected[v].delete(k);
  }
  state.lastClicked[v] = k;
  v === "ample" ? renderAmple() : renderSonnox();
});

$$(".filters").forEach((group) =>
  group.addEventListener("click", (e) => {
    const c = e.target.closest(".chip");
    if (!c) return;
    const vendor = group.dataset.vendor;
    state.filter[vendor] = c.dataset.filter;
    savePrefs();
    group.querySelectorAll(".chip").forEach((x) => x.classList.toggle("active", x === c));
    $(`.select-all[data-vendor="${vendor}"]`).checked = false;
    vendor === "ample" ? renderAmple() : renderSonnox();
  })
);

$("#select-needed").addEventListener("click", () => {
  const v = state.tab;
  state.selected[v] = new Set(products(v).filter((p) => p.needs_action).map((p) => keyOf(v, p)));
  v === "ample" ? renderAmple() : renderSonnox();
});

$("#clear-selection").addEventListener("click", () => {
  const v = state.tab;
  state.selected[v].clear();
  $$(`.select-all[data-vendor="${v}"]`).forEach((c) => (c.checked = false));
  v === "ample" ? renderAmple() : renderSonnox();
});

function selectedDownloadBytes() {
  if (state.tab !== "ample") return 0;
  let n = 0;
  for (const c of state.selected.ample) {
    const p = findProduct("ample", c);
    if (!p) continue;
    if ($("#inc-plugins").checked && p.plugin_url) n += state.remote[p.plugin_url] ?? 0;
    if ($("#inc-libraries").checked && p.library_url) n += state.remote[p.library_url] ?? 0;
  }
  return n;
}
$("#inc-plugins").addEventListener("change", () => updateInstallBar());
$("#inc-libraries").addEventListener("change", () => updateInstallBar());

function updateInstallBar() {
  const v = state.tab;
  const show = v === "ample" ? products("ample").length > 0 : products("sonnox").length > 0;
  $("#install-bar").classList.toggle("hidden", !show);
  $("#inc-libraries-wrap").classList.toggle("hidden", v !== "ample");
  const n = state.selected[v].size;
  const dl = selectedDownloadBytes();
  $("#selected-count").innerHTML = n ? `<strong>${n}</strong> selected${dl ? ` <span class="muted">· ${fmtBytes(dl)} download</span>` : ""}` : '<span class="muted">Nothing selected</span>';
  const anyInstalled = [...state.selected[v]].some((k) => {
    const p = findProduct(v, k);
    return p && (p.plugin_state !== "not_installed" || (p.library_state && !["not_installed", "missing"].includes(p.library_state)));
  });
  $("#install-btn").disabled = n === 0 || state.installing;
  $("#install-btn").title = state.installing ? "Wait for the current task to finish" : n === 0 ? "Select something first" : "";
  $("#uninstall-btn").disabled = !anyInstalled || state.installing;
  $("#uninstall-btn").title = !anyInstalled ? "Nothing selected is installed" : "";
  $("#clear-selection").disabled = n === 0;
  const busy = state.installing && $("#progress").classList.contains("hidden");
  $("#bar-progress").classList.toggle("hidden", !busy);
  $("#bar-progress").textContent = `${state.phaseText || "Working"}… Show progress`;
  const vs = state.settings?.vendors?.[v];
  const f = vs ? vs.formats.map((x) => FORMAT_LABEL[x]).join(" + ") : "";
  $("#formats-hint").textContent = f ? f : "";
}

// ---------- search & menus ----------

$$(".search").forEach((inp) =>
  inp.addEventListener("input", () => {
    const v = inp.dataset.vendor;
    state.search[v] = inp.value.trim().toLowerCase();
    v === "ample" ? renderAmple() : renderSonnox();
  })
);

document.addEventListener("click", (e) => {
  const trigger = e.target.closest("[data-menu]");
  $$(".menu-pop").forEach((m) => {
    if (!trigger || m.parentElement !== trigger.parentElement) m.classList.add("hidden");
  });
  if (trigger) trigger.parentElement.querySelector(".menu-pop").classList.toggle("hidden");
  else if (e.target.closest(".menu-pop button")) e.target.closest(".menu-pop").classList.add("hidden");
});

// ---------- Ample account ----------

$("#ample-signin").addEventListener("click", () => call("ample_sign_in"));
$("#ample-activation").addEventListener("click", () => call("ample_open_activation"));
$("#sonnox-signin").addEventListener("click", async () => {
  await call("sonnox_sign_in");
  toast("Sign in to sonnox.com in the window that opened, then close it.");
});
$("#ample-signin-big").addEventListener("click", () => call("ample_sign_in"));
$("#ample-refresh").addEventListener("click", async () => {
  const hasAccount = products("ample").length > 0;
  await call(hasAccount ? "ample_refresh" : "ample_sign_in");
  toast(hasAccount ? "Checking your Ample Sound account..." : "Sign in in the window that opened.");
  if (hasAccount) await refreshOverview(); // rescans drives right away
});
$("#ample-import").addEventListener("click", async () => {
  const path = await pickFile("Choose a saved MyAmpleSound page");
  if (!path) return;
  const n = await call("ample_import_html", { path });
  toast(`Loaded ${n} products from the saved page.`);
  await refreshOverview();
});
$("#ample-signout").addEventListener("click", async () => {
  await call("ample_sign_out");
  state.selected.ample.clear();
  await refreshOverview();
});
listen("ample-account-updated", async (e) => {
  toast(`Ample Sound account updated: ${e.payload} products.`);
  await refreshOverview();
});
listen("ample-login-required", () => toast("Please sign in to Ample Sound in the window that opened."));

// ---------- drive access ----------

let driveList = [];

async function loadDrives() {
  $("#drives-rows").innerHTML = `<tr><td colspan="3" class="muted">Checking...</td></tr>`;
  $("#drives-details").innerHTML = "";
  driveList = await call("drive_report");
  $("#drives-rows").innerHTML =
    driveList
      .map((d) => {
        const access = d.readable
          ? `<span class="badge ok">Allowed</span><div class="sub">${d.folders_ok} folders readable</div>`
          : `<span class="badge bad">Blocked</span><div class="sub bad" title="${esc(d.error ?? "")}">${esc(d.error ?? "")}</div>` +
            (d.folders_ok + d.folders_blocked ? `<div class="sub">${d.folders_ok} readable, ${d.folders_blocked} blocked</div>` : "");
        const libs = d.libraries.length
          ? `${d.libraries.length}<div class="sub" title="${esc(d.libraries.join("\n"))}">${esc(d.libraries.slice(0, 3).map((p) => p.split("/").pop()).join(", "))}${d.libraries.length > 3 ? "..." : ""}</div>`
          : '<span class="muted">0</span>';
        return `<tr><td class="path">${esc(d.path)}</td><td>${access}</td><td>${libs}</td></tr>`;
      })
      .join("") || `<tr><td colspan="3" class="muted">No drives connected.</td></tr>`;
  // Where libraries might be, for drives where none were recognised.
  const withHints = driveList.filter((d) => d.path.startsWith("/Volumes/") && d.readable && !d.libraries.length);
  $("#drives-details").innerHTML = withHints
    .map(
      (d) => `<details open><summary>${esc(d.path)}: no libraries recognised</summary>
        <div class="sub">Folders on the drive: ${esc(d.top_folders.join(", ") || "none")}</div>
        <div class="sub">Folders named "Ample" or "Library": ${d.hints.length ? "" : "none"}</div>
        <ul class="itemlist">${d.hints.map((h) => `<li>${esc(h)}</li>`).join("")}</ul></details>`
    )
    .join("");
  $("#drives-help").classList.toggle("hidden", driveList.every((d) => d.readable));
}

function driveReportText() {
  return driveList
    .map((d) =>
      [
        `${d.path}: ${d.readable ? "allowed" : "BLOCKED"}${d.error ? " (" + d.error + ")" : ""}`,
        `  folders readable ${d.folders_ok}, blocked ${d.folders_blocked}`,
        `  top folders: ${d.top_folders.join(", ")}`,
        `  libraries found: ${d.libraries.join(", ") || "none"}`,
        d.hints.length ? `  ample/library folders:\n${d.hints.map((h) => "    " + h).join("\n")}` : "",
      ].filter(Boolean).join("\n")
    )
    .join("\n\n");
}

$("#drives-copy").addEventListener("click", async () => {
  const text = driveReportText();
  try {
    await navigator.clipboard.writeText(text);
    toast("Report copied. Paste it into the chat.");
  } catch (_) {
    const ta = document.createElement("textarea");
    ta.value = text;
    document.body.appendChild(ta);
    ta.select();
    document.execCommand("copy");
    ta.remove();
    toast("Report copied. Paste it into the chat.");
  }
});

function openDrives() {
  $("#drives-dlg").showModal();
  loadDrives();
}
$("#settings-drives").addEventListener("click", openDrives);
$("#drives-recheck").addEventListener("click", async () => {
  await loadDrives();
  refreshOverview();
});
$("#open-privacy").addEventListener("click", () => call("open_privacy_settings"));

// ---------- Sonnox ----------

async function sonnoxRefresh(quiet = false) {
  try {
    const n = await invoke("sonnox_refresh");
    if (!quiet) toast(`Sonnox list updated: ${n} plugins.`);
    await refreshOverview();
  } catch (e) {
    if (!quiet) toast(`Could not load the Sonnox list: ${e}`, true);
  }
}
$("#sonnox-refresh").addEventListener("click", () => sonnoxRefresh(false));

// ---------- install ----------

const downloads = new Map();

/// Run an update to the progress panel; if you were at the bottom, stay at
/// the bottom. If you scrolled up to read something, leave you there.
function followProgress(update) {
  const box = $("#progress");
  const atBottom = box.scrollHeight - box.scrollTop - box.clientHeight < 40;
  update();
  if (atBottom) box.scrollTop = box.scrollHeight;
}

function showProgress(title) {
  $("#progress-title").textContent = title;
  $("#progress").classList.remove("hidden");
  $("#cancel-btn").classList.remove("hidden");
  $("#close-progress").classList.add("hidden");
}

$("#install-btn").addEventListener("click", async () => {
  const vendor = state.tab;
  const plugins = $("#inc-plugins").checked;
  const libraries = vendor === "ample" && $("#inc-libraries").checked;
  if (!plugins && !libraries) return toast("Choose plugins, libraries, or both.", true);
  if (libraries) {
    const libs = [...state.selected.ample].filter((c) => {
      const p = findProduct("ample", c);
      return p && !["up_to_date", "installed_unknown_build", "found_not_linked"].includes(p.library_state);
    }).length;
    if (libs > 1) {
      const ok = await askUser(
        `This downloads ${libs} sample libraries. Each one is several GB, so make sure you have the disk space. Libraries that are already installed or found on a drive are downloaded again only if they are selected and out of date. Continue?`,
        "Download libraries"
      );
      if (!ok) return;
    }
  }
  startInstall(vendor, [...state.selected[vendor]], plugins, libraries, {});
});

function resetProgress(title) {
  downloads.clear();
  $("#downloads").innerHTML = "";
  $("#steps").innerHTML = "";
  $("#results").innerHTML = "";
  $("#progress-phase").textContent = "";
  state.installing = true;
  updateInstallBar();
  showProgress(title);
}

function showStartError(e) {
  state.installing = false;
  updateInstallBar();
  $("#results").innerHTML = `<p class="bad">${esc(e)}</p>`;
  $("#close-progress").classList.remove("hidden");
  $("#cancel-btn").classList.add("hidden");
}

async function startInstall(vendor, codes, plugins, libraries, localFiles) {
  state.lastAction = "install";
  state.installVendor = vendor;
  resetProgress(`${VENDOR_NAME[vendor]}: installing ${codes.length} item(s)`);
  try {
    await invoke("install", { request: { vendor, codes, plugins, libraries, local_files: localFiles } });
  } catch (e) {
    showStartError(e);
  }
}

// ---------- uninstall ----------

const undlg = $("#uninstall-dlg");
let unReq = null;

async function loadUninstallPreview() {
  $("#un-confirm").disabled = true;
  $("#un-summary").textContent = "Finding installed files and measuring them...";
  $("#un-items").innerHTML = "";
  unReq.libraries = unReq.vendor === "ample" && $("#un-libraries").checked;
  try {
    const pv = await invoke("uninstall_preview", { request: unReq });
    const parts = [`${pv.products} item(s)`, `plugin files ${fmtBytes(pv.plugin_bytes)}`];
    if (unReq.libraries) parts.push(`libraries ${fmtBytes(pv.library_bytes)}`);
    $("#un-summary").textContent = pv.items.length
      ? `${parts.join(" · ")} · ${pv.items.length} files and folders`
      : "Nothing from the selection is installed.";
    $("#un-items").innerHTML = pv.items
      .map((i) => `<li>${esc(i.path)}<span class="k">${i.kind}${i.bytes != null ? " · " + fmtBytes(i.bytes) : ""}</span></li>`)
      .join("");
    $("#un-confirm").disabled = pv.items.length === 0;
  } catch (e) {
    $("#un-summary").textContent = String(e);
  }
}

$("#uninstall-btn").addEventListener("click", async () => {
  const vendor = state.tab;
  unReq = { vendor, codes: [...state.selected[vendor]], libraries: false, permanent: false };
  $("#un-title").textContent = `Uninstall ${unReq.codes.length} ${VENDOR_NAME[vendor]} item(s)`;
  $(".only-ample-un").classList.toggle("hidden", vendor !== "ample");
  $("#un-libraries").checked = false;
  $$('input[name="un-mode"]').forEach((r) => (r.checked = r.value === "trash"));
  undlg.showModal();
  loadUninstallPreview();
});
$("#un-libraries").addEventListener("change", loadUninstallPreview);

$("#un-confirm").addEventListener("click", async (e) => {
  e.preventDefault();
  unReq.permanent = $('input[name="un-mode"]:checked').value === "delete";
  if (unReq.permanent) {
    const ok = await askUser("Delete these files permanently? This cannot be undone.", "Delete permanently");
    if (!ok) return;
  }
  undlg.close();
  state.lastAction = "uninstall";
  state.installVendor = unReq.vendor;
  resetProgress(`${VENDOR_NAME[unReq.vendor]}: removing ${unReq.codes.length} item(s)`);
  try {
    await invoke("uninstall", { request: unReq });
  } catch (err) {
    showStartError(err);
  }
});

$("#cancel-btn").addEventListener("click", () => invoke("cancel_install"));
$("#close-progress").addEventListener("click", () => {
  $("#progress").classList.add("hidden");
  updateInstallBar();
});
$("#hide-progress").addEventListener("click", () => {
  $("#progress").classList.add("hidden");
  updateInstallBar();
});
$("#bar-progress").addEventListener("click", () => {
  $("#progress").classList.remove("hidden");
  updateInstallBar();
});

const PHASE_TEXT = {
  downloading: "Downloading",
  preparing: "Preparing",
  waiting_password: "Waiting for your password",
  installing: "Installing",
};
listen("install-phase", (e) => {
  const { phase, detail } = e.payload;
  if (phase === "idle") return;
  state.phaseText = PHASE_TEXT[phase] ?? phase;
  $("#progress-phase").textContent = `${state.phaseText}${detail ? " · " + detail : ""}`;
  updateInstallBar();
  // Cancel stops further downloads; it is hidden only while a product is mid-install.
  $("#cancel-btn").classList.toggle("hidden", phase === "waiting_password" || phase === "installing");
});

listen("install-download", (e) => followProgress(() => onDownload(e.payload)));
function onDownload(d) {
  const key = `${d.vendor}:${d.code}:${d.part}`;
  let el = downloads.get(key);
  if (!el) {
    el = document.createElement("div");
    el.className = "dl";
    const name = findProduct(d.vendor, d.code)?.name ?? d.code;
    el.innerHTML = `<div class="label"><span>${esc(name)} · ${esc(d.part)}</span><span class="amt"></span></div><div class="bar"><i></i></div>`;
    $("#downloads").appendChild(el);
    downloads.set(key, el);
  }
  const amt = el.querySelector(".amt");
  const bar = el.querySelector(".bar i");
  if (d.state === "downloading") {
    const pct = d.total ? Math.min(100, (d.downloaded / d.total) * 100) : 0;
    bar.style.width = `${pct}%`;
    el.classList.toggle("indeterminate", !d.total);
    amt.textContent = d.total ? `${fmtBytes(d.downloaded)} / ${fmtBytes(d.total)}` : d.downloaded ? fmtBytes(d.downloaded) : "Downloading...";
  } else if (d.state === "done") {
    el.classList.remove("indeterminate");
    el.classList.add("done");
    bar.style.width = "100%";
    amt.textContent = "Downloaded";
  } else if (d.state === "failed") {
    el.classList.remove("indeterminate");
    el.classList.add("failed");
    amt.textContent = "Failed";
    el.title = d.message ?? "";
  }
}

listen("install-step", (e) => followProgress(() => onStep(e.payload)));
function onStep(s) {
  let li = $(`#steps li[data-i="${s.index}"]`);
  if (!li) {
    li = document.createElement("li");
    li.dataset.i = s.index;
    $("#steps").appendChild(li);
  }
  li.className = s.state;
  li.textContent = s.label + (s.state === "failed" ? " (failed)" : "");
}

listen("install-finished", async (e) => {
  const r = e.payload;
  const vendor = r.vendor || state.installVendor || state.tab;
  state.installing = false;
  $("#cancel-btn").classList.add("hidden");
  $("#close-progress").classList.remove("hidden");
  $("#progress-phase").textContent = "Finished";
  const name = (c) => findProduct(vendor, c)?.name ?? c;
  const parts = [];
  if (r.succeeded.length) parts.push(`<p class="ok">Done: ${r.succeeded.map((c) => esc(name(c))).join(", ")}</p>`);
  for (const f of r.failed) parts.push(`<p class="bad">${f.code ? esc(name(f.code)) + ": " : ""}${esc(f.reason)}</p>`);
  for (const n of [...r.notes, ...r.follow_ups]) parts.push(`<p class="note">${esc(n)}</p>`);
  followProgress(() => ($("#results").innerHTML = parts.join("")));
  // After an uninstall keep the selection, ready for a clean reinstall.
  if (state.lastAction !== "uninstall") {
    state.selected[vendor] = new Set(r.failed.map((f) => f.code).filter(Boolean));
  }
  $("#progress-title").textContent = state.lastAction === "uninstall" ? "Uninstall finished" : "Install finished";
  if ($("#progress").classList.contains("hidden")) {
    const bad = r.failed.length;
    toast(`${state.lastAction === "uninstall" ? "Uninstall" : "Install"} finished${bad ? ` with ${bad} problem(s). Click "Show progress" for details.` : "."}`, bad > 0);
    if (bad) $("#bar-progress").textContent = "Finished with problems… Show";
  }
  await refreshOverview();
});

// ---------- settings ----------

const dlg = $("#settings");
let draft = null;
let pane = "ample";

function vdraft() {
  return draft.vendors[pane];
}

function renderCustomDirs() {
  const v = vdraft();
  $("#custom-dirs").innerHTML = ["au", "vst3", "vst2", "aax"]
    .map(
      (f) => `<div class="pathrow"><strong style="width:44px">${FORMAT_LABEL[f]}</strong>
      <span class="path">${esc(v.custom_dirs[f] ?? "(standard folder)")}</span>
      <button type="button" class="ghost" data-pick="${f}">Choose</button></div>`
    )
    .join("");
}

function scopeWarning(scope) {
  $("#scope-warning").textContent =
    scope === "custom"
      ? "Logic and GarageBand only load AU from the Components folders. Custom folders work in DAWs where you can add scan paths, like REAPER, Ableton Live and Cubase."
      : scope === "user"
      ? "Only your Mac user account will see these plugins. AAX still goes to the system folder because Pro Tools only looks there."
      : "";
}

function renderSearchDirs() {
  const v = vdraft();
  $("#search-dirs").innerHTML =
    (v.library_search_dirs || [])
      .map((d, i) => `<li><span class="path">${esc(d)}</span><button type="button" class="linkish" data-rm="${i}">Remove</button></li>`)
      .join("") || `<li class="muted">None added</li>`;
}

async function renderAliases() {
  const map = await invoke("sonnox_aliases").catch(() => ({}));
  const entries = Object.entries(map);
  $("#alias-list").innerHTML = entries.length
    ? entries
        .map(([k, id]) => `<li><span class="path">${esc(k.toLowerCase())} → ${esc(findProduct("sonnox", id)?.name ?? id)}</span><button type="button" class="linkish" data-unalias="${esc(k)}">Remove</button></li>`)
        .join("")
    : '<li class="muted">None</li>';
}
$("#alias-list").addEventListener("click", async (e) => {
  const k = e.target.dataset.unalias;
  if (!k) return;
  await call("sonnox_assign", { name: k, product: null });
  await renderAliases();
  refreshOverview();
});

function fillVendorPane() {
  const v = vdraft();
  $$('input[name="fmt"]').forEach((c) => (c.checked = v.formats.includes(c.value)));
  $("#standalone").checked = v.install_standalone;
  $("#aax-dsp").checked = v.install_aax_dsp;
  $("#show-legacy").checked = v.show_legacy;
  $$('input[name="scope"]').forEach((r) => (r.checked = r.value === v.plugin_scope));
  $("#custom-dirs").classList.toggle("hidden", v.plugin_scope !== "custom");
  renderCustomDirs();
  scopeWarning(v.plugin_scope);
  $("#lib-root").textContent = v.library_root ?? `${DEFAULT_LIB_ROOT} (default)`;
  $("#lib-root-error").textContent = "";
  renderSearchDirs();
  $$(".only-ample").forEach((x) => x.classList.toggle("hidden", pane !== "ample"));
  $$(".only-sonnox").forEach((x) => x.classList.toggle("hidden", pane !== "sonnox"));
  if (pane === "sonnox") renderAliases();
}

/// Copy the form's checkbox state for the current brand into the draft.
function readVendorPane() {
  if (pane === "general") return;
  const v = vdraft();
  v.formats = $$('input[name="fmt"]:checked').map((c) => c.value);
  v.install_standalone = $("#standalone").checked;
  v.install_aax_dsp = $("#aax-dsp").checked;
  v.show_legacy = $("#show-legacy").checked;
}

function showPane(p, keepForm = true) {
  if (keepForm) readVendorPane();
  pane = p;
  $$(".seg button").forEach((b) => b.classList.toggle("active", b.dataset.pane === p));
  $("#vendor-pane").classList.toggle("hidden", p === "general");
  $("#general-pane").classList.toggle("hidden", p !== "general");
  if (p !== "general") fillVendorPane();
}
$$(".seg button").forEach((b) => b.addEventListener("click", () => showPane(b.dataset.pane)));

$("#open-settings").addEventListener("click", async () => {
  draft = structuredClone(await call("get_settings"));
  $("#dl-dir").textContent = draft.download_dir;
  $("#keep-installers").checked = !!draft.keep_installers;
  $("#parallel").value = draft.max_parallel_downloads;
  pane = state.tab;
  showPane(state.tab, false); // the form is stale until filled; do not read it
  dlg.showModal();
});

$$('input[name="scope"]').forEach((r) =>
  r.addEventListener("change", () => {
    vdraft().plugin_scope = r.value;
    $("#custom-dirs").classList.toggle("hidden", r.value !== "custom");
    scopeWarning(r.value);
  })
);

$("#custom-dirs").addEventListener("click", async (e) => {
  const f = e.target.dataset.pick;
  if (!f) return;
  const dir = await pickFolder(`Folder for ${VENDOR_NAME[pane]} ${FORMAT_LABEL[f]} plugins`);
  if (!dir) return;
  vdraft().custom_dirs[f] = dir;
  renderCustomDirs();
});

$("#pick-lib-root").addEventListener("click", async () => {
  const dir = await pickFolder("Folder for new Ample Sound libraries");
  if (!dir) return;
  try {
    await invoke("check_library_path", { path: dir });
    vdraft().library_root = dir;
    $("#lib-root").textContent = dir;
    $("#lib-root-error").textContent = "";
    $("#lib-root-error").classList.remove("error");
  } catch (err) {
    $("#lib-root-error").textContent = String(err);
    $("#lib-root-error").classList.add("error");
  }
});

$("#add-search-dir").addEventListener("click", async () => {
  const dir = await pickFolder("Folder that holds Ample Sound libraries");
  if (!dir) return;
  const v = vdraft();
  v.library_search_dirs = v.library_search_dirs || [];
  if (!v.library_search_dirs.includes(dir)) v.library_search_dirs.push(dir);
  renderSearchDirs();
});
$("#search-dirs").addEventListener("click", (e) => {
  const i = e.target.dataset.rm;
  if (i === undefined) return;
  vdraft().library_search_dirs.splice(Number(i), 1);
  renderSearchDirs();
});

$("#pick-dl-dir").addEventListener("click", async () => {
  const dir = await pickFolder("Folder for downloads");
  if (!dir) return;
  draft.download_dir = dir;
  $("#dl-dir").textContent = dir;
});

$("#save-settings").addEventListener("click", async (e) => {
  e.preventDefault();
  readVendorPane();
  for (const [v, s] of Object.entries(draft.vendors)) {
    if (!s.formats.length) {
      showPane(v);
      return toast(`Choose at least one format for ${VENDOR_NAME[v] ?? v}.`, true);
    }
  }
  draft.keep_installers = $("#keep-installers").checked;
  draft.max_parallel_downloads = Number($("#parallel").value) || 3;
  try {
    state.settings = await call("save_settings", { settings: draft });
    dlg.close();
    toast("Settings saved.");
    await refreshOverview();
  } catch (_) { /* toast already shown */ }
});

// ---------- keyboard ----------

document.addEventListener("keydown", (e) => {
  const mod = e.metaKey || e.ctrlKey;
  const typing = e.target.closest("input:not([type=checkbox]):not([type=radio]), select, textarea");
  if (document.querySelector("dialog[open]")) return; // dialogs handle their own keys (Esc closes)
  if (mod && e.key.toLowerCase() === "f") {
    e.preventDefault();
    $(`.search[data-vendor="${state.tab}"]`).focus();
  } else if (mod && e.key.toLowerCase() === "r") {
    e.preventDefault(); // never reload the app window
    $(`#${state.tab}-refresh`).click();
  } else if (mod && (e.key === "1" || e.key === "2")) {
    e.preventDefault();
    setTab(e.key === "1" ? "ample" : "sonnox");
  } else if (mod && e.key === ",") {
    e.preventDefault();
    $("#open-settings").click();
  } else if (mod && e.key.toLowerCase() === "a" && !typing) {
    e.preventDefault();
    $(`.select-all[data-vendor="${state.tab}"]`).click();
  } else if (e.key === "Escape") {
    const search = $(`.search[data-vendor="${state.tab}"]`);
    if (!$$(".menu-pop").every((m) => m.classList.contains("hidden"))) {
      $$(".menu-pop").forEach((m) => m.classList.add("hidden"));
    } else if (search.value) {
      search.value = "";
      state.search[state.tab] = "";
      state.tab === "ample" ? renderAmple() : renderSonnox();
    } else if (!$("#progress").classList.contains("hidden")) {
      $("#progress").classList.add("hidden");
      updateInstallBar();
    } else if (typing) {
      e.target.blur();
    }
  }
});

// ---------- start ----------

(async function init() {
  loadPrefs();
  setTab(state.tab);
  state.settings = await call("get_settings");
  await refreshOverview();
  if (state.overview.busy) {
    state.installing = true;
    showProgress("Installing");
  }
  // Keep the Sonnox list fresh: reload it if it is missing or older than 12 hours.
  const last = state.overview.sonnox.fetched_at;
  if (!last || Date.now() - new Date(last).getTime() > 12 * 3600 * 1000) sonnoxRefresh(true);
})();

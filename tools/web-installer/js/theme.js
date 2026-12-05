// The theme maker (theme.html): change a theme of the J49 screen and see it as the thermostat
// draws it. The preview is the screen program itself, built for the browser
// (tools/j49-theme-preview -> preview/). The result is a .theme file: it goes to a thermostat
// with the installer page (step 7) or by hand into /var/lib/j49/themes/.
import { LANGS } from "./flags.js";
import init, { render, scenes, variables, add_font } from "../preview/j49_theme_preview.js";

const $ = id => document.getElementById(id);
const store = { get(k) { try { return localStorage.getItem(k); } catch (e) { return null; } }, set(k, v) { try { localStorage.setItem(k, v); } catch (e) { /* private window */ } } };
const parse = text => Object.fromEntries(text.split("\n").map(l => l.trim()).filter(l => l && !l.startsWith("#") && l.includes("=")).map(l => [l.slice(0, l.indexOf("=")).trim(), l.slice(l.indexOf("=") + 1).trim()]));
let texts = {}, fallback = {}, lang = "en";
const T = k => texts[k] || fallback[k] || k;
async function getText(url) { const r = await fetch(url, { cache: "no-store" }); if (!r.ok) throw new Error(url + ": " + r.status); return r.text(); }

// the colours of a theme, in the order of the default theme
const COLOURS = ["bg", "bg2", "surface", "surface2", "line", "dim", "text", "strong", "accent", "accent2", "heat", "ok", "error", "info"];
let FONTS = ["sora.ttf", "outfit.ttf"];   // the font files of the themes (fonts/fonts.txt)
let FONT_INFO = {};                        // file -> [kind, name]
const fontsLoaded = new Set(["sora.ttf", "outfit.ttf"]); // these two are built into the preview
/** Load a font file into the preview when it is not there yet; then draw again. */
async function ensureFont(file) {
  if (!ready || !file || fontsLoaded.has(file)) return;
  fontsLoaded.add(file);
  try { const r = await fetch("fonts/" + file); if (r.ok) add_font(file, new Uint8Array(await r.arrayBuffer())); } catch (e) { fontsLoaded.delete(file); }
  draw();
}
const DRAFT = "j49.theme.draft";
let base = {};   // the default theme
let th = {};     // the theme being made
let scene = "heating", sceneList = [], ready = false;

function say(msg, kind) { const s = $("state"); s.textContent = msg; s.className = "state" + (kind ? " " + kind : ""); }
const hex = v => /^[0-9a-fA-F]{6}$/.test(v || "") ? v.toLowerCase() : null;
const fileName = name => (name || "").toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "").slice(0, 24) || "my-theme";

/** The theme as the file the thermostat reads. `only`: a list of components to give as the face
 * for every mode instead of the faces (for the preview, which draws that one). */
function themeText(only = null) {
  const lines = [
    "# " + th.name + ": made with the J49 theme maker (" + location.origin + location.pathname + ").",
    "# Put it in /var/lib/j49/themes/ on the thermostat, or choose it on the installer page (step 7).",
    "# Keys that are missing keep the value of the default theme; docs/themes.md explains every key.",
    "name=" + th.name,
    "style=" + th.style,
  ];
  for (const k of COLOURS) lines.push(k + "=" + th[k]);
  for (const k of ["splash_text", "font_display", "font_text", "web_font", "dial"]) if (th[k] !== undefined && th[k] !== "") lines.push(k + "=" + th[k]);
  if (only) {
    for (const it of only) lines.push(itemLine(it));
  } else if (faces.some(f => f.items.length)) {
    lines.push("# the dial, as components of its own (docs/themes.md, \"Your own dial\"): first the face for every");
    lines.push("# mode; face=heat, face=cool, face=auto, face=off start the face of that mode (the thermostat");
    lines.push("# shows it by itself in that mode)");
    for (const f of faces) {
      if (!f.items.length) continue;
      if (f.name) lines.push("face=" + f.name);
      for (const it of f.items) lines.push(itemLine(it));
    }
  }
  return lines.join("\n") + "\n";
}

// ---------- the face: a dial of components (item= lines; docs/themes.md, src/face.rs) ----------
// the faces of the theme, one per mode: "" (every mode, no face= line), then heat, cool, auto,
// off (face=<mode>); a mode without components uses the face for every mode. items is the face
// being edited.
const MODES = ["", "heat", "cool", "auto", "off"];
const MODE_SCENE = { heat: "heating", cool: "cool", auto: "auto", off: "off" };
const SCENE_MODE = { heating: "heat", idle: "heat", cool: "cool", auto: "auto", off: "off" };
let faces = MODES.map(name => ({ name, items: [] }));
let fcur = 0;
let items = faces[0].items;  // [{kind, p: {key: value}}]
let sel = -1;    // the selected component
const KINDS = ["text", "box", "bar", "arc", "icon", "disc", "ring", "roomtick"];
// the keys a component of each kind has, in the order of the editor
const KEYS = {
  text: ["value", "x", "y", "w", "size", "font", "align", "color", "show"],
  box: ["x", "y", "w", "h", "radius", "color", "border", "color2", "show"],
  bar: ["value", "min", "max", "x", "y", "w", "h", "radius", "color", "color2", "show"],
  arc: ["value", "min", "max", "r", "w", "from", "to", "color", "color2", "show"],
  icon: ["icon", "x", "y", "size", "color", "color2", "show"],
  disc: ["x", "y", "r", "show"],
  ring: ["r"],
  roomtick: ["r", "w", "color"],
};
const NUMBERS = new Set(["x", "y", "w", "h", "size", "radius", "border", "r", "from", "to", "min", "max"]);
const DEFAULTS = {
  text: { value: "{target}", x: "0", y: "120", w: "320", size: "40", font: "display", align: "center", color: "strong" },
  box: { x: "100", y: "200", w: "120", h: "30", radius: "8", color: "surface" },
  bar: { value: "{humidity}", x: "110", y: "220", w: "100", h: "6", color: "info", color2: "surface2" },
  arc: { value: "{humidity}", r: "120", w: "6", from: "45", to: "315", color: "info", color2: "surface2" },
  icon: { icon: "flame", x: "152", y: "60", size: "16", color: "heat" },
  disc: { x: "160", y: "160", r: "122" },
  ring: { r: "152" },
  roomtick: {},
};
const PRESETS = {
  // the built-in dial, as components (to change it bit by bit)
  standard: `item=disc x=160 y=160 r=122
item=ring r=152
item=roomtick
item=icon icon=flame x=153 y=50 size=16 color=heat show={heating}
item=text x=0 y=68 w=320 size=16 color=state value={state}
item=text x=0 y=84 w=180 size=58 font=display color=text align=right value={target_whole} show={one_target}
item=text x=183 y=94 size=26 font=display color=text align=left value={target_rest} show={one_target}
item=text x=20 y=90 w=130 size=40 font=display color=heat align=right value={heat_to} show={auto}
item=text x=20 y=136 w=130 size=11 color=heat align=right value={heat_label} show={auto}
item=text x=170 y=90 w=130 size=40 font=display color=info align=left value={cool_to} show={auto}
item=text x=170 y=136 w=130 size=11 color=info align=left value={cool_label} show={auto}
item=text x=0 y=96 w=320 size=48 color=dim value={off_text} show=!heat_mode
item=text x=0 y=160 w=320 size=26 font=display color=info value={room}
item=text x=0 y=204 w=320 size=14 color=dim value={now}
item=text x=0 y=222 w=320 size=14 color=dim value={next}
item=text x=0 y=246 w=320 size=20 font=display color=text value={clock}
item=icon icon=wifi x=150 y=289 size=17 color=text color2=line`,
  big: `item=ring r=154
item=roomtick
item=text x=0 y=40 w=320 size=15 color=dim value={clock}
item=icon icon=flame x=153 y=64 size=16 color=heat show={heating}
item=text x=0 y=84 w=320 size=14 color=state value={state}
item=text x=0 y=102 w=320 size=96 font=display color=strong value={target_whole} show={one_target}
item=text x=214 y=118 w=60 size=30 font=display color=dim align=left value={target_rest} show={one_target}
item=text x=10 y=112 w=145 size=56 font=display color=heat align=right value={heat_to} show={auto}
item=text x=10 y=176 w=145 size=12 color=heat align=right value={heat_label} show={auto}
item=text x=165 y=112 w=145 size=56 font=display color=info align=left value={cool_to} show={auto}
item=text x=165 y=176 w=145 size=12 color=info align=left value={cool_label} show={auto}
item=text x=0 y=124 w=320 size=56 color=dim value={off_text} show=!heat_mode
item=box x=90 y=214 w=140 h=1 color=line
item=icon icon=drop x=100 y=228 size=14 color=info
item=text x=118 y=226 w=60 size=18 font=display color=info align=left value={room}
item=bar x=186 y=234 w=40 h=5 value={humidity} color=info color2=surface2
item=icon icon=wifi x=151 y=286 size=18 color=text color2=line`,
};
let VARS = [];   // [name, what] from the preview

/** key=value pairs; a value in double quotes may hold spaces (as face.rs reads them) */
function pairs(s) {
  const out = []; const re = /([^\s=]+)(?:=("([^"]*)"|\S*))?/g; let m;
  while ((m = re.exec(s))) out.push([m[1], m[3] !== undefined ? m[3] : (m[2] || "")]);
  return out;
}
function parseItems(text) {
  const out = [];
  for (const l of text.split("\n").map(x => x.trim())) {
    if (!l.startsWith("item=")) continue;
    const ps = pairs(l.slice(5));
    if (!ps.length || !KINDS.includes(ps[0][0])) continue;
    out.push({ kind: ps[0][0], p: Object.fromEntries(ps.slice(1)) });
  }
  return out;
}
/** The faces of a theme file: item= lines before any face= line (every mode), then one per
 * face=<mode> line. Other face names are kept out (the thermostat does not use them). */
function parseFaces(text) {
  const out = MODES.map(name => ({ name, items: [] }));
  let cur = out[0];
  for (const l of text.split("\n").map(x => x.trim())) {
    if (l.startsWith("face=")) { cur = out.find(f => f.name === l.slice(5).trim().toLowerCase()) || null; continue; }
    const one = parseItems(l);
    if (one.length && cur) cur.items.push(one[0]);
  }
  return out;
}
/** The face the thermostat shows in a scene: that of its mode, else the face for every mode. */
function faceFor(sc) {
  const f = faces.find(f => f.name && f.name === SCENE_MODE[sc]);
  return f && f.items.length ? f.items : faces[0].items;
}
function renderFaces() {
  const s = $("f-face"); s.textContent = "";
  faces.forEach((f, i) => {
    const o = document.createElement("option"); o.value = i;
    o.textContent = T("tm.faces." + (f.name || "all")) + (f.name && !f.items.length ? " — " + T("tm.faces.same") : "");
    s.appendChild(o);
  });
  s.value = fcur;
  $("f-face-copy").disabled = fcur === 0;
}
function useFace(i) {
  fcur = i; items = faces[i].items; sel = -1;
  // show the scene of that mode
  if (faces[i].name) { scene = MODE_SCENE[faces[i].name]; document.querySelectorAll("#scenes button").forEach(b => b.setAttribute("aria-pressed", b.dataset.scene === scene)); }
  renderFaces(); renderList(); changed();
}
function itemLine(it) {
  return "item=" + it.kind + Object.entries(it.p).filter(([, v]) => v !== "").map(([k, v]) => " " + k + "=" + (/[\s"]/.test(v) ? '"' + v.replace(/"/g, "") + '"' : v)).join("");
}
function summary(it) {
  const p = it.p;
  if (it.kind === "text") return p.value || "";
  if (it.kind === "icon") return p.icon || "flame";
  if (it.kind === "bar" || it.kind === "arc") return p.value || "";
  if (it.kind === "ring" || it.kind === "disc") return "r " + (p.r || "");
  return [p.x, p.y].filter(Boolean).join(", ");
}
function faceChanged() { renderList(); changed(); }

function renderList() {
  const list = $("f-list"); list.textContent = "";
  $("f-preset").value = items.length ? "own" : "";
  items.forEach((it, i) => {
    const li = document.createElement("li");
    li.setAttribute("aria-selected", i === sel);
    li.innerHTML = "<b></b><span></span>";
    li.querySelector("b").textContent = T("tm.k." + it.kind);
    li.querySelector("span").textContent = summary(it);
    for (const [label, fn] of [["↑", () => move(i, -1)], ["↓", () => move(i, 1)], ["⧉", () => { items.splice(i + 1, 0, { kind: it.kind, p: { ...it.p } }); sel = i + 1; faceChanged(); }], ["✕", () => { items.splice(i, 1); sel = Math.min(sel, items.length - 1); faceChanged(); }]]) {
      const b = document.createElement("button"); b.textContent = label; b.title = T({ "↑": "tm.up", "↓": "tm.down", "⧉": "tm.copy", "✕": "tm.remove" }[label]);
      b.setAttribute("aria-label", b.title);
      b.onclick = e => { e.stopPropagation(); fn(); };
      li.appendChild(b);
    }
    li.onclick = () => { sel = i; renderList(); draw(); };
    list.appendChild(li);
  });
  renderEditor();
}
function move(i, d) {
  const j = i + d; if (j < 0 || j >= items.length) return;
  [items[i], items[j]] = [items[j], items[i]]; sel = j; faceChanged();
}
function colourSelect(cur) {
  const s = document.createElement("select");
  for (const k of [...COLOURS, "state", "track", "custom"]) { const o = document.createElement("option"); o.value = k; o.textContent = k === "custom" ? T("tm.custom") : k; s.appendChild(o); }
  s.value = COLOURS.includes(cur) || cur === "state" || cur === "track" ? cur : (cur ? "custom" : "");
  return s;
}
function renderEditor() {
  const box = $("f-edit"); box.textContent = "";
  const it = items[sel]; box.hidden = !it;
  if (!it) return;
  for (const k of KEYS[it.kind]) {
    const row = document.createElement("div"); row.className = "row";
    const label = document.createElement("label"); label.textContent = T("tm.p." + k); row.appendChild(label);
    const set = v => { if (v === "" || v === undefined) delete it.p[k]; else it.p[k] = String(v); changed(); const li = $("f-list").children[sel]; if (li) li.querySelector("span").textContent = summary(it); };
    let el;
    if (NUMBERS.has(k)) {
      el = document.createElement("input"); el.type = "number"; el.step = "1"; el.value = it.p[k] ?? ""; el.oninput = () => set(el.value);
    } else if (k === "font") {
      el = document.createElement("select"); for (const [v, t] of [["", "tm.font.text"], ["display", "tm.font.display"]]) { const o = document.createElement("option"); o.value = v; o.textContent = T(t); el.appendChild(o); }
      el.value = it.p.font || ""; el.onchange = () => set(el.value);
    } else if (k === "align") {
      el = document.createElement("select"); for (const v of ["left", "center", "right"]) { const o = document.createElement("option"); o.value = v; o.textContent = T("tm.align." + v); el.appendChild(o); }
      el.value = it.p.align || "center"; el.onchange = () => set(el.value);
    } else if (k === "icon") {
      el = document.createElement("select"); for (const v of ["flame", "drop", "wifi"]) { const o = document.createElement("option"); o.value = v; o.textContent = T("tm.icon." + v); el.appendChild(o); }
      el.value = it.p.icon || "flame"; el.onchange = () => set(el.value);
    } else if (k === "color" || k === "color2") {
      el = document.createElement("span");
      const s = colourSelect(it.p[k] || ""); const c = document.createElement("input"); c.type = "color";
      c.value = "#" + (hex(it.p[k]) || "ffffff"); c.hidden = s.value !== "custom";
      s.onchange = () => { c.hidden = s.value !== "custom"; set(s.value === "custom" ? c.value.slice(1) : s.value); };
      c.oninput = () => set(c.value.slice(1));
      el.append(s, c);
    } else if (k === "show") {
      el = document.createElement("span");
      const neg = (it.p.show || "").startsWith("!");
      const s = document.createElement("select");
      const o0 = document.createElement("option"); o0.value = ""; o0.textContent = T("tm.always"); s.appendChild(o0);
      for (const [v] of VARS.filter(([n]) => ["heating", "heat_mode", "away", "schedule", "touched", "busy", "wifi"].includes(n))) { const o = document.createElement("option"); o.value = v; o.textContent = v; s.appendChild(o); }
      s.value = (it.p.show || "").replace(/^!/, "").replace(/[{}]/g, "");
      const n = document.createElement("select");
      for (const [v, t] of [["", "tm.when"], ["!", "tm.when_not"]]) { const o = document.createElement("option"); o.value = v; o.textContent = T(t); n.appendChild(o); }
      n.value = neg ? "!" : "";
      const upd = () => set(s.value ? n.value + "{" + s.value + "}" : "");
      s.onchange = upd; n.onchange = upd;
      el.append(n, s);
    } else {
      // value: a text with variables; the list puts one in at the cursor
      el = document.createElement("span");
      const t = document.createElement("input"); t.type = "text"; t.value = it.p.value || ""; t.oninput = () => set(t.value);
      const v = document.createElement("select");
      const o0 = document.createElement("option"); o0.value = ""; o0.textContent = T("tm.insert_var"); v.appendChild(o0);
      for (const [name, what] of VARS) { const o = document.createElement("option"); o.value = name; o.textContent = name; o.title = what; v.appendChild(o); }
      v.onchange = () => { if (!v.value) return; const at = t.selectionStart ?? t.value.length; t.value = t.value.slice(0, at) + "{" + v.value + "}" + t.value.slice(at); v.value = ""; set(t.value); };
      el.append(t, " ", v);
    }
    row.appendChild(el);
    const d = document.createElement("div"); d.className = "d"; d.textContent = T("tm.p." + k + ".d"); row.appendChild(d);
    box.appendChild(row);
  }
}
/** the box of a component on the screen, for selecting and moving it (approximate for texts) */
function bbox(it) {
  const n = k => parseFloat(it.p[k] || DEFAULTS[it.kind][k] || 0) || 0;
  if (it.kind === "text") { const s = n("size") || 16; const w = n("w") || s * Math.max(1, (it.p.value || "").length) * 0.6; return [n("x"), n("y"), w, s * 1.25]; }
  if (it.kind === "icon") { const s = n("size") || 16; return [n("x"), n("y"), s, s]; }
  if (it.kind === "disc") { const r = n("r"); return [n("x") - r, n("y") - r, 2 * r, 2 * r]; }
  if (["ring", "arc", "roomtick"].includes(it.kind)) { const r = n("r") || 152; return [160 - r, 160 - r, 2 * r, 2 * r]; }
  return [n("x"), n("y"), n("w"), Math.max(n("h"), 2)];
}
function overlay(canvas) {
  const it = items[sel]; if (!it) return;
  const g = canvas.getContext("2d"); const [x, y, w, h] = bbox(it);
  g.save(); g.setLineDash([4, 3]); g.strokeStyle = "#ffcc00"; g.lineWidth = 1; g.strokeRect(x + 0.5, y + 0.5, w, h); g.restore();
}
function setupDrag() {
  const cv = $("screen"); let drag = null;
  const pos = e => { const r = cv.getBoundingClientRect(); return [(e.clientX - r.left) * 320 / r.width, (e.clientY - r.top) * 320 / r.height]; };
  cv.addEventListener("pointerdown", e => {
    if (!items.length) return;
    const [px, py] = pos(e);
    // the topmost component under the pointer (the ring and the disc last: they are large)
    let hit = -1;
    for (let i = items.length - 1; i >= 0; i--) { if (["ring", "disc", "roomtick", "arc"].includes(items[i].kind)) continue; const [x, y, w, h] = bbox(items[i]); if (px >= x && px <= x + w && py >= y && py <= y + h) { hit = i; break; } }
    if (hit < 0) return;
    sel = hit; renderList(); draw();
    const it = items[hit];
    if (!("x" in KEYS[it.kind].reduce((o, k) => (o[k] = 1, o), {}))) return;
    drag = { px, py, x: parseFloat(it.p.x || 0), y: parseFloat(it.p.y || 0) };
    cv.setPointerCapture(e.pointerId); cv.classList.add("drag");
  });
  cv.addEventListener("pointermove", e => {
    if (!drag) return;
    const [px, py] = pos(e); const it = items[sel];
    it.p.x = String(Math.round(drag.x + px - drag.px)); it.p.y = String(Math.round(drag.y + py - drag.py));
    changed();
  });
  const end = () => { if (drag) { drag = null; cv.classList.remove("drag"); renderEditor(); const li = $("f-list").children[sel]; if (li) li.querySelector("span").textContent = summary(items[sel]); } };
  cv.addEventListener("pointerup", end); cv.addEventListener("pointercancel", end);
}
function setupFace() {
  const add = $("f-add");
  const o0 = document.createElement("option"); o0.value = ""; o0.dataset.t = "tm.add"; add.appendChild(o0);
  for (const k of KINDS) { const o = document.createElement("option"); o.value = k; o.dataset.t = "tm.k." + k; add.appendChild(o); }
  add.onchange = () => {
    const k = add.value; add.value = ""; if (!k) return;
    if ((k === "ring") && items.some(i => i.kind === "ring")) { sel = items.findIndex(i => i.kind === "ring"); renderList(); return; }
    items.push({ kind: k, p: { ...DEFAULTS[k] } }); sel = items.length - 1; faceChanged();
  };
  $("f-preset").onchange = e => {
    const v = e.target.value;
    if (v === "own") return;
    if (items.length && !confirm(T("tm.face.replace"))) { e.target.value = ""; return; }
    items = faces[fcur].items = v ? parseItems(PRESETS[v]) : []; sel = -1; faceChanged();
  };
  $("f-face").onchange = e => useFace(parseInt(e.target.value, 10));
  // a face of a mode starts as a copy of the face for every mode
  $("f-face-copy").onclick = () => {
    if (fcur === 0) return;
    if (items.length && !confirm(T("tm.face.replace"))) return;
    items = faces[fcur].items = faces[0].items.map(it => ({ kind: it.kind, p: { ...it.p } })); sel = -1; renderFaces(); faceChanged();
  };
  setupDrag();
}


function load(values, fs = null) {
  faces = fs || MODES.map(name => ({ name, items: [] })); fcur = 0; items = faces[0].items; sel = -1;
  // read as the thermostat reads a theme: flat unless it says soft, no gradient without a
  // second colour (apply_theme in tools/j49-screen/src/lib.rs)
  values = { style: "flat", ...values };
  if (!("bg2" in values) && values.bg) values.bg2 = values.bg;
  if (!("accent2" in values) && values.accent) values.accent2 = values.accent;
  th = { ...base };
  for (const [k, v] of Object.entries(values)) {
    if (COLOURS.includes(k)) { if (hex(v)) th[k] = hex(v); }
    else th[k] = v;
  }
  if (!["soft", "flat"].includes(th.style)) th.style = base.style;
  if (!FONTS.includes(th.font_display)) th.font_display = base.font_display;
  if (!FONTS.includes(th.font_text)) th.font_text = base.font_text;
  th.dial = String(Math.min(30, Math.max(6, parseInt(th.dial, 10) || 16)));
  th.name = (th.name || "").toUpperCase().slice(0, 16);
  th.splash_text = (th.splash_text || "").slice(0, 8);
  delete th.item; delete th.face;
  fill();
  ensureFont(th.font_display); ensureFont(th.font_text);
  renderFaces();
  renderList();
}

function fill() {
  $("k-name").value = th.name;
  $("k-style").value = th.style;
  $("k-dial").value = th.dial; $("o-dial").textContent = th.dial + " px";
  $("k-splash_text").value = th.splash_text;
  $("k-font_display").value = th.font_display;
  $("k-font_text").value = th.font_text;
  for (const k of COLOURS) { $("c-" + k).value = "#" + th[k]; $("h-" + k).textContent = th[k]; }
  changed(false);
}

let pending = false;
function changed(keep = true) {
  $("text").textContent = themeText();
  if (keep) store.set(DRAFT, themeText());
  if (!ready || pending) return;
  pending = true;
  requestAnimationFrame(() => { pending = false; draw(); });
}

function fontOptions() {
  for (const id of ["k-font_display", "k-font_text"]) {
    const sel = $(id); const cur = sel.value; sel.textContent = "";
    const want = id === "k-font_display" ? "numbers" : "text";
    // the fonts made for this use first, then the others
    for (const group of [want, want === "numbers" ? "text" : "numbers", "art"]) {
      const g = document.createElement("optgroup"); g.label = T("tm.fonts." + group);
      for (const f of FONTS.filter(f => (FONT_INFO[f] || [])[0] === group)) { const o = document.createElement("option"); o.value = f; o.textContent = FONT_INFO[f][1]; g.appendChild(o); }
      sel.appendChild(g);
    }
    sel.value = cur || th[id.slice(2)];
  }
}
function paint(canvas, key) {
  // the main screen draws the face being edited; the small ones what the thermostat would show
  const px = render(themeText(canvas.id === "screen" ? items : faceFor(key)), key, lang);
  const img = new ImageData(new Uint8ClampedArray(px.buffer, px.byteOffset, px.length), 320, 320);
  canvas.getContext("2d").putImageData(img, 0, 0);
}
function draw() {
  paint($("screen"), scene);
  if (["heating", "idle", "off", "auto", "cool"].includes(scene)) overlay($("screen"));
  for (const c of document.querySelectorAll("#all canvas")) paint(c, c.dataset.scene);
  $("screen").setAttribute("aria-label", T("tm.scene." + scene));
}

function build() {
  // the colour rows
  const box = $("colours");
  for (const k of COLOURS) {
    const row = document.createElement("div"); row.className = "row";
    row.innerHTML = '<label></label><span><input type="color"><span class="hex"></span></span><div class="d"></div>';
    const [label, , d] = row.children;
    const input = row.querySelector("input"), h = row.querySelector(".hex");
    input.id = "c-" + k; h.id = "h-" + k; label.htmlFor = input.id;
    label.dataset.t = "tm.c." + k; d.dataset.t = "tm.c." + k + ".d";
    input.oninput = () => { th[k] = input.value.slice(1).toLowerCase(); h.textContent = th[k]; changed(); };
    box.appendChild(row);
  }
  fontOptions();
  $("k-name").oninput = e => { th.name = e.target.value.toUpperCase().replace(/[^A-Z0-9 _-]/g, "").slice(0, 16); changed(); };
  $("k-style").onchange = e => { th.style = e.target.value; changed(); };
  $("k-dial").oninput = e => { th.dial = e.target.value; $("o-dial").textContent = th.dial + " px"; changed(); };
  $("k-splash_text").oninput = e => { th.splash_text = e.target.value.slice(0, 8); changed(); };
  $("k-font_display").onchange = e => { th.font_display = e.target.value; changed(); ensureFont(th.font_display); };
  $("k-font_text").onchange = e => { th.font_text = e.target.value; changed(); ensureFont(th.font_text); };
  $("save").onclick = () => {
    if (!th.name.trim()) { say(T("tm.need_name"), "bad"); $("k-name").focus(); return; }
    const a = document.createElement("a");
    a.href = URL.createObjectURL(new Blob([themeText()], { type: "text/plain" }));
    a.download = fileName(th.name) + ".theme";
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 1000);
    say(T("tm.saved").replace("{file}", a.download), "ok");
  };
  $("open").onchange = async e => {
    const f = e.target.files[0]; e.target.value = "";
    if (!f) return;
    const text = await f.text();
    const v = parse(text);
    if (!COLOURS.some(k => hex(v[k]))) { say(T("tm.not_a_theme"), "bad"); return; }
    if (!v.name) v.name = f.name.replace(/\.theme$/, "").toUpperCase();
    load(v, parseFaces(text)); store.set(DRAFT, themeText());
    say(T("tm.opened").replace("{file}", f.name), "ok");
  };
  // The thermostat's own page gets the theme in its address (#theme=...): this page is on
  // https and may not send it to a thermostat on the home network itself; it can open its page.
  $("send-addr").value = store.get("j49.addr") || "";
  $("send").onclick = () => {
    const addr = $("send-addr").value.trim().replace(/^https?:\/\//, "").replace(/\/.*$/, "");
    if (!/^[A-Za-z0-9.:-]+$/.test(addr)) { say(T("tm.send.need_addr"), "bad"); $("send-addr").focus(); return; }
    if (!th.name.trim()) { say(T("tm.need_name"), "bad"); $("k-name").focus(); return; }
    store.set("j49.addr", addr);
    const b64 = btoa(String.fromCharCode(...new TextEncoder().encode(themeText()))).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
    window.open("http://" + addr + "/#theme=" + b64, "_blank", "noopener");
    say(T("tm.send.done"), "ok");
  };
  $("reset").onclick = () => { load({ ...base, name: "" }, []); store.set(DRAFT, ""); say(""); };
}

async function setLang(code) {
  if (!(code in LANGS)) code = "en";
  try { texts = parse(await getText("lang/" + code + ".txt")); } catch (e) { texts = {}; code = "en"; }
  lang = code; store.set("j49.lang", code); document.documentElement.lang = code;
  document.querySelectorAll("#flags button").forEach(b => b.setAttribute("aria-pressed", b.dataset.lang === code));
  document.title = T("tm.title");
  document.querySelectorAll("[data-t]").forEach(e => e.textContent = T(e.dataset.t));
  document.querySelectorAll("#scenes button").forEach(b => b.textContent = T("tm.scene." + b.dataset.scene));
  fontOptions();
  renderFaces();
  renderList();
  if (ready) draw();
}

// ---------- start ----------
for (const [code, flag] of Object.entries(LANGS)) {
  const b = document.createElement("button");
  b.dataset.lang = code; b.innerHTML = flag; b.onclick = () => setLang(code);
  $("flags").appendChild(b);
}
try { fallback = parse(await getText("lang/en.txt")); } catch (e) { fallback = {}; }
try {
  const list = (await getText("fonts/fonts.txt")).split("\n").filter(l => l && !l.startsWith("#")).map(l => l.split("\t"));
  if (list.length) { FONTS = list.map(l => l[0]); FONT_INFO = Object.fromEntries(list.map(l => [l[0], [l[1], l[2]]])); }
} catch (e) { FONT_INFO = { "sora.ttf": ["numbers", "Sora"], "outfit.ttf": ["text", "Outfit"] }; }
build();
base = parse(await getText("themes/default.theme"));
base.name = "";
const draft = store.get(DRAFT);
setupFace();
load(draft ? parse(draft) : { ...base, name: "" }, draft ? parseFaces(draft) : undefined);
await setLang(store.get("j49.lang") || ((navigator.language || "en").slice(0, 2)));
try {
  await init();
  sceneList = scenes().trim().split("\n").map(l => l.split("\t")[0]);
  VARS = variables().trim().split("\n").map(l => l.split("\t"));
  renderEditor();
  for (const k of sceneList) {
    const b = document.createElement("button");
    b.dataset.scene = k; b.textContent = T("tm.scene." + k); b.setAttribute("aria-pressed", k === scene);
    b.onclick = () => { scene = k; document.querySelectorAll("#scenes button").forEach(x => x.setAttribute("aria-pressed", x.dataset.scene === k)); draw(); };
    $("scenes").appendChild(b);
    const c = document.createElement("canvas"); c.width = c.height = 320; c.dataset.scene = k; c.title = T("tm.scene." + k);
    c.onclick = () => b.click();
    $("all").appendChild(c);
  }
  ready = true;
  $("loading").hidden = true;
  draw();
  ensureFont(th.font_display); ensureFont(th.font_text);
} catch (e) {
  $("loading").textContent = T("tm.no_preview") + " (" + e.message + ")";
}

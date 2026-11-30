// The theme maker (theme.html): change a theme of the J49 screen and see it as the thermostat
// draws it. The preview is the screen program itself, built for the browser
// (tools/j49-theme-preview -> preview/). The result is a .theme file: it goes to a thermostat
// with the installer page (step 7) or by hand into /var/lib/j49/themes/.
import { LANGS } from "./flags.js";
import init, { render, scenes } from "../preview/j49_theme_preview.js";

const $ = id => document.getElementById(id);
const store = { get(k) { try { return localStorage.getItem(k); } catch (e) { return null; } }, set(k, v) { try { localStorage.setItem(k, v); } catch (e) { /* private window */ } } };
const parse = text => Object.fromEntries(text.split("\n").map(l => l.trim()).filter(l => l && !l.startsWith("#") && l.includes("=")).map(l => [l.slice(0, l.indexOf("=")).trim(), l.slice(l.indexOf("=") + 1).trim()]));
let texts = {}, fallback = {}, lang = "en";
const T = k => texts[k] || fallback[k] || k;
async function getText(url) { const r = await fetch(url, { cache: "no-store" }); if (!r.ok) throw new Error(url + ": " + r.status); return r.text(); }

// the colours of a theme, in the order of the default theme
const COLOURS = ["bg", "bg2", "surface", "surface2", "line", "dim", "text", "strong", "accent", "accent2", "heat", "ok", "error", "info"];
const FONTS = ["sora.ttf", "outfit.ttf"];
const DRAFT = "j49.theme.draft";
let base = {};   // the default theme
let th = {};     // the theme being made
let scene = "heating", sceneList = [], ready = false;

function say(msg, kind) { const s = $("state"); s.textContent = msg; s.className = "state" + (kind ? " " + kind : ""); }
const hex = v => /^[0-9a-fA-F]{6}$/.test(v || "") ? v.toLowerCase() : null;
const fileName = name => (name || "").toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "").slice(0, 24) || "my-theme";

/** The theme as the file the thermostat reads. */
function themeText() {
  const lines = [
    "# " + th.name + ": made with the J49 theme maker (" + location.origin + location.pathname + ").",
    "# Put it in /var/lib/j49/themes/ on the thermostat, or choose it on the installer page (step 7).",
    "# Keys that are missing keep the value of the default theme; docs/themes.md explains every key.",
    "name=" + th.name,
    "style=" + th.style,
  ];
  for (const k of COLOURS) lines.push(k + "=" + th[k]);
  for (const k of ["splash_text", "font_display", "font_text", "web_font", "dial"]) if (th[k] !== undefined && th[k] !== "") lines.push(k + "=" + th[k]);
  return lines.join("\n") + "\n";
}

function load(values) {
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
  fill();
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

function paint(canvas, key) {
  const px = render(themeText(), key, lang);
  const img = new ImageData(new Uint8ClampedArray(px.buffer, px.byteOffset, px.length), 320, 320);
  canvas.getContext("2d").putImageData(img, 0, 0);
}
function draw() {
  paint($("screen"), scene);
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
  for (const id of ["k-font_display", "k-font_text"]) for (const f of FONTS) { const o = document.createElement("option"); o.value = f; o.textContent = f.replace(".ttf", ""); $(id).appendChild(o); }
  $("k-name").oninput = e => { th.name = e.target.value.toUpperCase().replace(/[^A-Z0-9 _-]/g, "").slice(0, 16); changed(); };
  $("k-style").onchange = e => { th.style = e.target.value; changed(); };
  $("k-dial").oninput = e => { th.dial = e.target.value; $("o-dial").textContent = th.dial + " px"; changed(); };
  $("k-splash_text").oninput = e => { th.splash_text = e.target.value.slice(0, 8); changed(); };
  $("k-font_display").onchange = e => { th.font_display = e.target.value; changed(); };
  $("k-font_text").onchange = e => { th.font_text = e.target.value; changed(); };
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
    const v = parse(await f.text());
    if (!COLOURS.some(k => hex(v[k]))) { say(T("tm.not_a_theme"), "bad"); return; }
    if (!v.name) v.name = f.name.replace(/\.theme$/, "").toUpperCase();
    load(v); store.set(DRAFT, themeText());
    say(T("tm.opened").replace("{file}", f.name), "ok");
  };
  $("reset").onclick = () => { load({ ...base, name: "" }); store.set(DRAFT, ""); say(""); };
}

async function setLang(code) {
  if (!(code in LANGS)) code = "en";
  try { texts = parse(await getText("lang/" + code + ".txt")); } catch (e) { texts = {}; code = "en"; }
  lang = code; store.set("j49.lang", code); document.documentElement.lang = code;
  document.querySelectorAll("#flags button").forEach(b => b.setAttribute("aria-pressed", b.dataset.lang === code));
  document.title = T("tm.title");
  document.querySelectorAll("[data-t]").forEach(e => e.textContent = T(e.dataset.t));
  document.querySelectorAll("#scenes button").forEach(b => b.textContent = T("tm.scene." + b.dataset.scene));
  if (ready) draw();
}

// ---------- start ----------
for (const [code, flag] of Object.entries(LANGS)) {
  const b = document.createElement("button");
  b.dataset.lang = code; b.innerHTML = flag; b.onclick = () => setLang(code);
  $("flags").appendChild(b);
}
try { fallback = parse(await getText("lang/en.txt")); } catch (e) { fallback = {}; }
build();
base = parse(await getText("themes/default.theme"));
base.name = "";
const draft = store.get(DRAFT);
load(draft ? parse(draft) : { ...base, name: "" });
await setLang(store.get("j49.lang") || ((navigator.language || "en").slice(0, 2)));
try {
  await init();
  sceneList = scenes().trim().split("\n").map(l => l.split("\t")[0]);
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
} catch (e) {
  $("loading").textContent = T("tm.no_preview") + " (" + e.message + ")";
}

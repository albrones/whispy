// The home pages, / and /fr/: install tabs, copy buttons and the menu bar demo.
// Their texts come from the page itself (#page-data, docs/site/{en,fr}.json).
"use strict";
const $ = (id) => document.getElementById(id);
const text = JSON.parse($("page-data").textContent);
const calm = matchMedia("(prefers-reduced-motion: reduce)");
const platform = (navigator.userAgentData && navigator.userAgentData.platform) || navigator.platform || "";
const linux = /linux|x11/i.test(platform) && !/android/i.test(navigator.userAgent);

if (linux) document.querySelector("h1 .key").textContent = text.linux_key;

/* Install tabs */
const tabs = [...document.querySelectorAll("[role=tab]")];
function choose(tab, focus) {
  for (const t of tabs) {
    const chosen = t === tab;
    t.setAttribute("aria-selected", chosen);
    t.tabIndex = chosen ? 0 : -1;
    $(t.getAttribute("aria-controls")).hidden = !chosen;
  }
  if (focus) tab.focus();
}
tabs.forEach((tab, i) => {
  tab.onclick = () => choose(tab);
  tab.onkeydown = (e) => {
    const to = { ArrowRight: i + 1, ArrowLeft: i - 1 + tabs.length, Home: 0, End: tabs.length - 1 }[e.key];
    if (to === undefined) return;
    e.preventDefault();
    choose(tabs[to % tabs.length], true);
  };
});
choose($(linux ? "o-deb" : "o-mac"));
$("tabs").hidden = false;

/* Copy and share */
async function copy(button, value) {
  try {
    await navigator.clipboard.writeText(value);
  } catch {
    return;
  }
  button.dataset.label ??= button.textContent;
  button.textContent = text.copied;
  setTimeout(() => (button.textContent = button.dataset.label), 1600);
}
for (const button of document.querySelectorAll(".copy")) {
  button.onclick = () => copy(button, button.previousElementSibling.textContent);
}
$("share").onclick = (e) => {
  const url = document.querySelector("link[rel=canonical]").href;
  if (navigator.share) navigator.share({ title: "Whispy", url }).catch(() => {});
  else copy(e.currentTarget, url);
};

/* The trial, under the demo: nothing of it is fetched before the first click. */
let trial = null;
let openings = 0; // closing, or opening again, takes the place of an opening that waits for its files
// What ui.js imports, and itself.
const TRIAL = ["ui", "engine", "files", "mic"].map((name) => new URL(`try/${name}.js`, document.currentScript.src));
async function openTrial(again = false) {
  const opening = ++openings;
  $("try").hidden = false;
  $("try-open").textContent = text.try.close;
  $("try-open").setAttribute("aria-expanded", "true");
  $("try-box").dataset.phase = "loading";
  $("try-problem").hidden = true;
  $("try-status").textContent = text.try.checking;
  if (!again) {
    $("try").focus({ preventScroll: true });
    // At once: the microphone question of a phone stops a smooth scroll halfway.
    $("try").scrollIntoView({ block: innerWidth > 940 ? "nearest" : "start", behavior: "instant" });
  }
  try {
    // Safari never asks again for a module it failed to import: only import what can be had.
    if (!trial) await Promise.all(TRIAL.map(async (file) => (await fetch(file)).ok || Promise.reject(new Error(`no ${file}`))));
    trial ??= await import("./try/ui.js");
  } catch (error) {
    console.error(error);
    if (opening !== openings) return;
    $("try-status").textContent = "";
    $("try-box").dataset.phase = "broken";
    $("try-problem-text").textContent = navigator.onLine ? text.try.failed : text.try.cut;
    $("try-problem").hidden = false;
    $("try-again").onclick = () => openTrial(true);
    return;
  }
  if (opening === openings) trial.open();
}
function closeTrial() {
  openings++;
  trial?.close();
  $("try").hidden = true;
  $("try-open").textContent = $("try-open").dataset.label;
  $("try-open").setAttribute("aria-expanded", "false");
}
$("try-open").dataset.label = $("try-open").textContent;
$("try-open").onclick = (e) => {
  if (e.detail > 1) return; // the second half of a double click
  if ($("try").hidden) openTrial();
  else closeTrial();
};

/* The demo: two dictations, then the menu, for as long as it is on screen. */
const WAVE = ["⠖⠉⠉⠑", "⡠⠖⠉⠉", "⣠⡠⠖⠉", "⣄⣠⡠⠖", "⠢⣄⣠⡠", "⠙⠢⣄⣠", "⠉⠙⠢⣄", "⠊⠉⠙⠢", "⠜⠊⠉⠙", "⡤⠜⠊⠉", "⣀⡤⠜⠊", "⢤⣀⡤⠜", "⠣⢤⣀⡤", "⠑⠣⢤⣀", "⠉⠑⠣⢤", "⠋⠉⠑⠣"];
const REST = "⣀⣤⣶⣤";
const bars = [...$("pill").children];
let beat = null;
// Asking for less motion stops the demo where it is, for good.
const sleep = (ms) =>
  new Promise((next, stop) => setTimeout(() => (calm.matches ? stop(new Error("reduced motion")) : next()), ms));

function caption(label, words = "") {
  const all = document.createElement("span");
  const said = document.createElement("em");
  said.textContent = words;
  all.append(label, said);
  $("caption").replaceChildren(all);
}
function listen(on) {
  document.body.classList.toggle("pressing", on);
  $("pill").classList.toggle("shown", on);
  clearInterval(beat);
  if (!on) {
    $("tray").textContent = REST;
    return;
  }
  let i = 0;
  beat = setInterval(() => {
    i++;
    $("tray").textContent = WAVE[i % WAVE.length];
    const level = 0.55 + 0.45 * Math.sin(i * 0.55);
    bars.forEach((bar, k) => {
      const shape = 0.45 + 0.55 * (1 - Math.abs(k - 5) / 5);
      bar.style.height = 5 + 30 * level * shape * (0.6 + 0.4 * Math.sin(i * 0.9 + k * 0.9) ** 2) + "px";
    });
  }, 90);
}
function point(target) {
  const scene = $("scene").getBoundingClientRect();
  const box = target.getBoundingClientRect();
  $("pointer").style.left = box.left - scene.left + box.width / 2 + "px";
  $("pointer").style.top = box.top - scene.top + box.height / 2 + "px";
}
function openMenu(on) {
  $("tray").classList.toggle("active", on);
  $("menu").classList.toggle("open", on);
  if (!on) $("pointer").removeAttribute("style");
}
function rest() {
  const [said, written] = text.phrases[0];
  listen(false);
  openMenu(false);
  $("menu-copy").classList.add("on");
  $("output").textContent = written;
  caption(text.listening, said);
}
async function dictate([said, written]) {
  $("output").textContent = "";
  caption(text.ready);
  await sleep(900);
  listen(true);
  const words = said.split(" ");
  for (let i = 1; i <= words.length; i++) {
    caption(text.listening, words.slice(0, i).join(" "));
    await sleep(230);
  }
  await sleep(350);
  listen(false);
  caption(text.working);
  await sleep(320);
  $("output").textContent = written;
  caption(text.done);
  await sleep(3000);
}
async function showMenu() {
  point($("tray"));
  caption(text.menu);
  await sleep(800);
  openMenu(true);
  await sleep(900);
  point($("menu-copy"));
  await sleep(800);
  $("menu-copy").classList.toggle("on");
  await sleep(900);
  $("menu-copy").classList.toggle("on");
  await sleep(700);
  openMenu(false);
}
function onScreen() {
  const box = $("scene").getBoundingClientRect();
  return !document.hidden && box.bottom > 0 && box.top < innerHeight;
}
async function play() {
  for (let k = 0; ; k++) {
    while (!onScreen()) await sleep(300);
    await dictate(text.phrases[k % 2]);
    if (k % 2) await showMenu();
  }
}
if (calm.matches) rest();
else play().catch(rest);

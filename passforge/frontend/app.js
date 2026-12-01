"use strict";

const slots = [
  ["icon", "Icon", "76 × 76 / 114 × 114"],
  ["logo", "Logo", "320 × 100 / 480 × 150"],
  ["primary", "Primary", "252 × 60 / 378 × 90"],
  ["thumbnail", "Thumbnail", "180 × 180 / 270 × 270"],
  ["background", "Background", "690 × 1010 / 1035 × 1515"],
  ["artwork", "Background Artwork", "716 × 896 / 1074 × 1344"],
  ["strip", "Strip", "750 × 246 / 1125 × 369"],
  ["footer", "Footer", "572 × 30 / 858 × 45"],
];
const state = new Map();
const output = document.querySelector("#slots");
const exportButton = document.querySelector("#export");
let pending = 0;

function refreshExport() {
  exportButton.disabled = pending > 0 || ![...state.values()].some((item) => item.result);
}

function refreshMock() {
  for (const name of ["logo", "icon"]) {
    const element = document.querySelector(`#mock-${name}`);
    const data = state.get(name).result?.variants[0].data;
    element.hidden = !data;
    if (data) element.src = data;
    else element.removeAttribute("src");
  }
  document.querySelector("#mock-logo-placeholder").hidden = !!state.get("logo").result;
  const background = state.get("background").result?.variants[0].data;
  document.querySelector("#wallet").style.backgroundImage = background ? `linear-gradient(#0f172a44,#0f172aaa), url("${background}")` : "";
}

function displayResult(item) {
  item.results.replaceChildren();
  if (!item.result) return;
  for (const variant of item.result.variants) {
    const card = document.createElement("div");
    card.className = "result";
    const preview = document.createElement("div");
    preview.className = "checker";
    const image = document.createElement("img");
    image.src = variant.data;
    image.alt = `${item.title} @${variant.scale}x`;
    preview.append(image);
    const detail = document.createElement("p");
    detail.textContent = `@${variant.scale}x · ${variant.width} × ${variant.height}px · RGBA / alpha`;
    const link = document.createElement("a");
    link.className = "button download";
    link.href = variant.data;
    link.download = `${item.name === "artwork" ? "backgroundArtwork" : item.name}@${variant.scale}x.png`;
    link.textContent = "Download PNG";
    card.append(preview, detail, link);
    item.results.append(card);
  }
}

async function generate(name, source) {
  const item = state.get(name);
  item.source = source;
  const sequence = ++item.sequence;
  item.result = null;
  displayResult(item);
  refreshMock();
  item.status.textContent = "Processing…";
  item.status.className = "slot-status";
  const form = new FormData();
  form.append("slot", name);
  if (source instanceof File) form.append("file", source);
  else form.append("url", source);
  for (const key of ["fit", "padding", "tolerance"]) form.append(key, item.element.querySelector(`.${key}`).value);
  form.append("remove_bg", String(item.element.querySelector(".remove-bg").checked));
  pending++;
  refreshExport();
  try {
    const response = await fetch("/api/process", { method: "POST", body: form });
    const payload = await response.json().catch(() => { throw new Error(`Server error (${response.status})`); });
    if (!response.ok) throw new Error(payload.error || `Server error (${response.status})`);
    if (sequence !== item.sequence) return false;
    item.result = payload;
    item.status.textContent = "Ready";
    displayResult(item);
    refreshMock();
    return true;
  } catch (error) {
    if (sequence === item.sequence) {
      item.status.textContent = error instanceof Error ? error.message : "Processing failed";
      item.status.classList.add("error");
    }
    return false;
  } finally {
    pending--;
    refreshExport();
  }
}

async function start(name, source) {
  if (source instanceof File && source.size >= 25 * 1024 * 1024) {
    const item = state.get(name);
    item.status.textContent = "File must be smaller than 25 MiB (including upload metadata).";
    item.status.classList.add("error");
    return;
  }
  const generated = await generate(name, source);
  if (generated && name === "background" && state.get(name).element.querySelector(".also-artwork").checked) {
    await generate("artwork", source);
  }
}

for (const [name, title, sizes] of slots) {
  const element = document.querySelector("#slot-template").content.firstElementChild.cloneNode(true);
  element.querySelector(".slot-title").textContent = title;
  element.querySelector(".slot-sizes").textContent = `@2x / @3x: ${sizes} px`;
  const drop = element.querySelector(".drop");
  const input = element.querySelector('input[type="file"]');
  const item = { name, title, element, results: element.querySelector(".results"), status: element.querySelector(".slot-status"), source: null, result: null, sequence: 0 };
  state.set(name, item);
  if (["background", "artwork", "strip"].includes(name)) element.querySelector(".fit").value = "cover";
  if (name === "background") element.querySelector(".artwork-option").hidden = false;
  drop.addEventListener("click", () => input.click());
  drop.addEventListener("keydown", (event) => {
    if (event.key === "Enter" || event.key === " ") { event.preventDefault(); input.click(); }
  });
  input.addEventListener("change", () => { if (input.files[0]) start(name, input.files[0]); input.value = ""; });
  for (const eventName of ["dragenter", "dragover"]) drop.addEventListener(eventName, (event) => { event.preventDefault(); drop.classList.add("dragging"); });
  for (const eventName of ["dragleave", "drop"]) drop.addEventListener(eventName, (event) => { event.preventDefault(); drop.classList.remove("dragging"); });
  drop.addEventListener("drop", (event) => { if (event.dataTransfer.files[0]) start(name, event.dataTransfer.files[0]); });
  element.querySelector(".from-url").addEventListener("click", () => {
    const url = element.querySelector(".url").value.trim();
    if (url) start(name, url);
    else { item.status.textContent = "Enter an image URL."; item.status.classList.add("error"); }
  });
  for (const control of element.querySelectorAll(".options input, .options select")) {
    control.addEventListener("change", () => { if (item.source) start(name, item.source); });
  }
  output.append(element);
}
refreshMock();

for (const id of ["foreground", "label"]) {
  document.querySelector(`#${id}`).addEventListener("input", (event) => document.querySelector("#wallet").style.setProperty(`--${id}`, event.target.value));
}

exportButton.addEventListener("click", async () => {
  exportButton.disabled = true;
  const original = exportButton.textContent;
  exportButton.textContent = "Preparing ZIP…";
  try {
    const ids = [...state.values()].filter((item) => item.result).map((item) => item.result.id);
    const response = await fetch("/api/export-zip", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ ids }) });
    if (!response.ok) {
      const payload = await response.json().catch(() => ({}));
      throw new Error(payload.error || `Export failed (${response.status})`);
    }
    const url = URL.createObjectURL(await response.blob());
    const link = document.createElement("a");
    link.href = url;
    link.download = "apple-wallet-assets.zip";
    link.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  } catch (error) {
    alert(error instanceof Error ? error.message : "Export failed");
  } finally {
    exportButton.textContent = original;
    refreshExport();
  }
});

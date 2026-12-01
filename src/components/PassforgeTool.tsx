"use client";

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { ChangeEvent, DragEvent, KeyboardEvent } from "react";
import { useLanguage } from "@/contexts/LanguageContext";
import { PASSFORGE_API_URL } from "@/lib/dev-tools";

type ToolboxCopy = ReturnType<typeof useLanguage>["t"]["toolbox"];
type PassforgeCopy = ToolboxCopy["passforge"];
type SlotName = keyof PassforgeCopy["slots"];

interface PassforgeVariant {
  scale: number;
  width: number;
  height: number;
  has_alpha: boolean;
  data: string;
}

interface PassforgeResult {
  id: string;
  slot: string;
  variants: PassforgeVariant[];
}

interface SlotOptions {
  fit: "contain" | "cover";
  padding: number;
  removeBg: boolean;
  tolerance: number;
  alsoArtwork: boolean;
}

interface SlotState {
  source: File | string | null;
  url: string;
  result: PassforgeResult | null;
  status: "idle" | "processing" | "ready" | "error";
  message: string;
  options: SlotOptions;
}

const SLOT_SIZES: Record<SlotName, string> = {
  icon: "76 × 76 / 114 × 114",
  logo: "320 × 100 / 480 × 150",
  primary: "252 × 60 / 378 × 90",
  thumbnail: "180 × 180 / 270 × 270",
  background: "690 × 1010 / 1035 × 1515",
  artwork: "716 × 896 / 1074 × 1344",
  strip: "750 × 246 / 1125 × 369",
  footer: "572 × 30 / 858 × 45",
};

const SLOT_ORDER: SlotName[] = ["icon", "logo", "primary", "thumbnail", "background", "artwork", "strip", "footer"];
const COVER_SLOTS: SlotName[] = ["background", "artwork", "strip"];
const MAX_UPLOAD_BYTES = 25 * 1024 * 1024;
const ACCEPTED_FILES = ".svg,.png,.jpg,.jpeg,.webp,image/svg+xml,image/png,image/jpeg,image/webp";

function apiUrl(path: string) {
  return `${PASSFORGE_API_URL.replace(/\/$/, "")}${path}`;
}

function initialSlot(name: SlotName): SlotState {
  return {
    source: null,
    url: "",
    result: null,
    status: "idle",
    message: "",
    options: {
      fit: COVER_SLOTS.includes(name) ? "cover" : "contain",
      padding: 0,
      removeBg: false,
      tolerance: 20,
      alsoArtwork: false,
    },
  };
}

function initialState() {
  return Object.fromEntries(SLOT_ORDER.map((name) => [name, initialSlot(name)])) as Record<SlotName, SlotState>;
}

function downloadName(name: SlotName, scale: number) {
  return `${name === "artwork" ? "backgroundArtwork" : name}@${scale}x.png`;
}

function fieldClass() {
  return "rounded-md border border-slate-700 bg-slate-950 px-2 py-1.5 text-sm text-slate-100 outline-none transition-colors focus:border-cyan-400";
}

export function PassforgeTool({ framed = true }: { framed?: boolean }) {
  const { t } = useLanguage();
  const copy = t.toolbox.passforge;
  const [slots, setSlots] = useState<Record<SlotName, SlotState>>(initialState);
  const [foreground, setForeground] = useState("#ffffff");
  const [labelColor, setLabelColor] = useState("#94a3b8");
  const [isExporting, setIsExporting] = useState(false);
  const [exportError, setExportError] = useState("");
  const sequences = useRef<Record<SlotName, number>>(
    Object.fromEntries(SLOT_ORDER.map((name) => [name, 0])) as Record<SlotName, number>,
  );
  const slotsRef = useRef(slots);

  useEffect(() => {
    slotsRef.current = slots;
  }, [slots]);

  const pending = useMemo(() => SLOT_ORDER.filter((name) => slots[name].status === "processing").length, [slots]);
  const hasResults = useMemo(() => SLOT_ORDER.some((name) => slots[name].result), [slots]);

  const patchSlot = useCallback((name: SlotName, patch: Partial<SlotState>) => {
    setSlots((current) => ({ ...current, [name]: { ...current[name], ...patch } }));
  }, []);

  const generate = useCallback(
    async (name: SlotName, source: File | string, options: SlotOptions) => {
      const sequence = ++sequences.current[name];
      patchSlot(name, { source, result: null, status: "processing", message: copy.processing });

      const form = new FormData();
      form.append("slot", name);
      if (source instanceof File) {
        form.append("file", source);
      } else {
        form.append("url", source);
      }
      form.append("fit", options.fit);
      form.append("padding", String(options.padding));
      form.append("tolerance", String(options.tolerance));
      form.append("remove_bg", String(options.removeBg));

      try {
        const response = await fetch(apiUrl("/api/process"), { method: "POST", body: form });
        const payload = (await response.json().catch(() => null)) as PassforgeResult | { error?: string } | null;

        if (!response.ok || !payload || !("variants" in payload)) {
          const message =
            payload && "error" in payload && payload.error ? payload.error : `${copy.serverError} (${response.status})`;
          throw new Error(message);
        }

        if (sequence !== sequences.current[name]) {
          return false;
        }

        patchSlot(name, { result: payload, status: "ready", message: copy.ready });
        return true;
      } catch (error) {
        if (sequence === sequences.current[name]) {
          patchSlot(name, {
            result: null,
            status: "error",
            message: error instanceof Error ? error.message : copy.failed,
          });
        }
        return false;
      }
    },
    [copy.failed, copy.processing, copy.ready, copy.serverError, patchSlot],
  );

  const start = useCallback(
    async (name: SlotName, source: File | string, optionsOverride?: SlotOptions) => {
      const options = optionsOverride ?? slotsRef.current[name].options;

      if (source instanceof File && source.size >= MAX_UPLOAD_BYTES) {
        patchSlot(name, { status: "error", message: copy.tooLarge });
        return;
      }

      const generated = await generate(name, source, options);

      if (generated && name === "background" && options.alsoArtwork) {
        await generate("artwork", source, slotsRef.current.artwork.options);
      }
    },
    [copy.tooLarge, generate, patchSlot],
  );

  function updateOptions(name: SlotName, patch: Partial<SlotOptions>) {
    const nextOptions = { ...slots[name].options, ...patch };
    patchSlot(name, { options: nextOptions });

    const source = slots[name].source;
    if (source && !("alsoArtwork" in patch)) {
      void start(name, source, nextOptions);
    }
  }

  function handleFileChange(name: SlotName, event: ChangeEvent<HTMLInputElement>) {
    const file = event.target.files?.[0];
    if (file) {
      void start(name, file);
    }
    event.target.value = "";
  }

  function handleDrop(name: SlotName, event: DragEvent<HTMLDivElement>) {
    event.preventDefault();
    event.currentTarget.classList.remove("border-cyan-400");
    const file = event.dataTransfer.files?.[0];
    if (file) {
      void start(name, file);
    }
  }

  function handleLoadUrl(name: SlotName) {
    const url = slots[name].url.trim();
    if (url) {
      void start(name, url);
    } else {
      patchSlot(name, { status: "error", message: copy.enterUrl });
    }
  }

  async function handleExport() {
    setIsExporting(true);
    setExportError("");

    try {
      const ids = SLOT_ORDER.map((name) => slots[name].result?.id).filter((id): id is string => Boolean(id));
      const response = await fetch(apiUrl("/api/export-zip"), {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ ids }),
      });

      if (!response.ok) {
        const payload = (await response.json().catch(() => ({}))) as { error?: string };
        throw new Error(payload.error || `${copy.exportFailed} (${response.status})`);
      }

      const url = URL.createObjectURL(await response.blob());
      const link = document.createElement("a");
      link.href = url;
      link.download = "apple-wallet-assets.zip";
      link.click();
      window.setTimeout(() => URL.revokeObjectURL(url), 1000);
    } catch (error) {
      setExportError(error instanceof Error ? error.message : copy.exportFailed);
    } finally {
      setIsExporting(false);
    }
  }

  const logoData = slots.logo.result?.variants[0]?.data;
  const iconData = slots.icon.result?.variants[0]?.data;
  const backgroundData = slots.background.result?.variants[0]?.data;

  return (
    <div className={framed ? "rounded-xl border border-slate-700 bg-slate-800/50 p-6" : ""}>
      <div className="mb-6 flex flex-col gap-4 md:flex-row md:items-end md:justify-between">
        <p className="max-w-2xl text-sm text-slate-300">{copy.intro}</p>
        <div className="flex flex-col items-start gap-2 md:items-end">
          <button
            type="button"
            data-testid="passforge-export"
            onClick={() => void handleExport()}
            disabled={isExporting || pending > 0 || !hasResults}
            className="rounded-md bg-cyan-400 px-5 py-3 text-sm font-semibold text-cyan-950 transition-colors hover:bg-cyan-300 disabled:cursor-not-allowed disabled:opacity-40"
          >
            {isExporting ? copy.preparing : copy.exportZip}
          </button>
          {exportError ? <p className="text-sm text-rose-300">{exportError}</p> : null}
        </div>
      </div>

      <div className="grid gap-6 xl:grid-cols-[minmax(0,1.5fr)_minmax(290px,0.8fr)]">
        <section aria-label={copy.title} className="order-2 xl:order-1">
          <p className="mb-4 rounded-xl border border-cyan-900 bg-cyan-950/40 p-4 text-sm leading-relaxed text-cyan-100">
            {copy.notice}
          </p>

          <div className="space-y-4">
            {SLOT_ORDER.map((name) => {
              const slot = slots[name];
              const inputId = `passforge-file-${name}`;

              return (
                <article key={name} className="rounded-xl border border-slate-700 bg-slate-900 p-5">
                  <div className="mb-3 flex items-start justify-between gap-3">
                    <div>
                      <h3 className="text-lg text-white">{copy.slots[name]}</h3>
                      <p className="text-xs text-slate-400">
                        @2x / @3x: {SLOT_SIZES[name]} px
                      </p>
                    </div>
                    <p
                      aria-live="polite"
                      className={`text-right text-xs ${slot.status === "error" ? "text-rose-300" : "text-cyan-300"}`}
                    >
                      {slot.message}
                    </p>
                  </div>

                  <div
                    role="button"
                    tabIndex={0}
                    onClick={() => document.getElementById(inputId)?.click()}
                    onKeyDown={(event: KeyboardEvent<HTMLDivElement>) => {
                      if (event.key === "Enter" || event.key === " ") {
                        event.preventDefault();
                        document.getElementById(inputId)?.click();
                      }
                    }}
                    onDragEnter={(event) => {
                      event.preventDefault();
                      event.currentTarget.classList.add("border-cyan-400");
                    }}
                    onDragOver={(event) => {
                      event.preventDefault();
                      event.currentTarget.classList.add("border-cyan-400");
                    }}
                    onDragLeave={(event) => {
                      event.preventDefault();
                      event.currentTarget.classList.remove("border-cyan-400");
                    }}
                    onDrop={(event) => handleDrop(name, event)}
                    className="flex min-h-[110px] cursor-pointer flex-col items-center justify-center gap-2 rounded-lg border border-dashed border-slate-600 bg-slate-950/60 p-4 text-center text-slate-100 transition-colors hover:border-cyan-400 focus-visible:border-cyan-400 focus-visible:outline-none"
                  >
                    <strong>{copy.dropTitle}</strong>
                    <span className="text-xs text-slate-400">{copy.dropHint}</span>
                    <input
                      id={inputId}
                      type="file"
                      accept={ACCEPTED_FILES}
                      hidden
                      onChange={(event) => handleFileChange(name, event)}
                    />
                  </div>

                  <div className="mt-3 flex flex-col gap-2 sm:flex-row">
                    <input
                      type="url"
                      value={slot.url}
                      onChange={(event) => patchSlot(name, { url: event.target.value })}
                      onKeyDown={(event) => {
                        if (event.key === "Enter") {
                          event.preventDefault();
                          handleLoadUrl(name);
                        }
                      }}
                      placeholder={copy.urlPlaceholder}
                      aria-label={copy.urlLabel}
                      className={`${fieldClass()} min-w-0 flex-1 px-3 py-2`}
                    />
                    <button
                      type="button"
                      onClick={() => handleLoadUrl(name)}
                      className="whitespace-nowrap rounded-md border border-slate-700 bg-slate-800 px-4 py-2 text-sm font-semibold text-slate-100 transition-colors hover:border-cyan-400 hover:text-white"
                    >
                      {copy.loadUrl}
                    </button>
                  </div>

                  <div className="mt-4 flex flex-wrap items-center gap-x-5 gap-y-3 text-xs text-slate-300">
                    <label className="flex items-center gap-2">
                      {copy.fit}
                      <select
                        value={slot.options.fit}
                        onChange={(event) => updateOptions(name, { fit: event.target.value as SlotOptions["fit"] })}
                        className={fieldClass()}
                      >
                        <option value="contain">{copy.contain}</option>
                        <option value="cover">{copy.cover}</option>
                      </select>
                    </label>
                    <label className="flex items-center gap-2">
                      {copy.padding}
                      <input
                        type="number"
                        min={0}
                        max={30}
                        value={slot.options.padding}
                        onChange={(event) => updateOptions(name, { padding: Number(event.target.value) || 0 })}
                        className={`${fieldClass()} w-16`}
                      />
                      %
                    </label>
                    <label className="flex items-center gap-2">
                      <input
                        type="checkbox"
                        checked={slot.options.removeBg}
                        onChange={(event) => updateOptions(name, { removeBg: event.target.checked })}
                        className="accent-cyan-500"
                      />
                      {copy.removeBackground}
                    </label>
                    <label className="flex items-center gap-2">
                      {copy.tolerance}
                      <input
                        type="number"
                        min={1}
                        max={100}
                        value={slot.options.tolerance}
                        onChange={(event) => updateOptions(name, { tolerance: Number(event.target.value) || 1 })}
                        className={`${fieldClass()} w-16`}
                      />
                    </label>
                    {name === "background" ? (
                      <label className="flex items-center gap-2">
                        <input
                          type="checkbox"
                          checked={slot.options.alsoArtwork}
                          onChange={(event) => updateOptions(name, { alsoArtwork: event.target.checked })}
                          className="accent-cyan-500"
                        />
                        {copy.alsoArtwork}
                      </label>
                    ) : null}
                  </div>

                  {slot.result ? (
                    <div className="mt-4 grid gap-3 sm:grid-cols-2">
                      {slot.result.variants.map((variant) => (
                        <div key={variant.scale} className="min-w-0 rounded-lg border border-slate-700 p-3">
                          <div
                            className="flex h-[120px] items-center justify-center overflow-hidden rounded-md"
                            style={{
                              backgroundColor: "#cbd5e1",
                              backgroundImage:
                                "linear-gradient(45deg,#94a3b8 25%,transparent 25%),linear-gradient(-45deg,#94a3b8 25%,transparent 25%),linear-gradient(45deg,transparent 75%,#94a3b8 75%),linear-gradient(-45deg,transparent 75%,#94a3b8 75%)",
                              backgroundSize: "20px 20px",
                              backgroundPosition: "0 0,0 10px,10px -10px,-10px 0",
                            }}
                          >
                            {/* eslint-disable-next-line @next/next/no-img-element -- data: URL generated by the API */}
                            <img
                              src={variant.data}
                              alt={`${copy.slots[name]} @${variant.scale}x`}
                              className="max-h-full max-w-full object-contain"
                            />
                          </div>
                          <p className="mt-2 break-words text-xs text-slate-300">
                            @{variant.scale}x · {variant.width} × {variant.height}px · RGBA
                          </p>
                          <a
                            href={variant.data}
                            download={downloadName(name, variant.scale)}
                            className="mt-2 block rounded-md border border-slate-700 bg-slate-800 px-3 py-2 text-center text-xs font-semibold text-slate-100 transition-colors hover:border-cyan-400 hover:text-white"
                          >
                            {copy.download}
                          </a>
                        </div>
                      ))}
                    </div>
                  ) : null}
                </article>
              );
            })}
          </div>
        </section>

        <aside className="order-1 xl:order-2">
          <div className="rounded-xl border border-slate-700 bg-slate-900 p-5 xl:sticky xl:top-6">
            <p className="text-xs font-bold uppercase tracking-[0.2em] text-cyan-300">{copy.preview}</p>
            <h3 className="mt-1 text-lg text-white">{copy.previewTitle}</h3>
            <p className="mb-4 text-xs text-slate-400">{copy.previewHint}</p>

            <div
              className="mx-auto flex aspect-[1/1.28] w-full max-w-[330px] flex-col justify-between overflow-hidden rounded-[20px] bg-[#26344b] bg-cover bg-center p-[22px] shadow-[0_20px_50px_#0007]"
              style={{
                color: foreground,
                backgroundImage: backgroundData
                  ? `linear-gradient(#0f172a44,#0f172aaa), url("${backgroundData}")`
                  : undefined,
              }}
            >
              <div className="flex min-h-[45px] items-center gap-2.5">
                {logoData ? (
                  // eslint-disable-next-line @next/next/no-img-element -- data: URL generated by the API
                  <img src={logoData} alt="" className="max-h-[45px] max-w-[65%] object-contain object-left" />
                ) : (
                  <span className="text-[0.7rem] tracking-[0.15em]">{copy.yourLogo}</span>
                )}
                {iconData ? (
                  // eslint-disable-next-line @next/next/no-img-element -- data: URL generated by the API
                  <img src={iconData} alt="" className="ml-auto max-h-[45px] max-w-[45px] object-contain" />
                ) : null}
              </div>
              <div className="flex flex-col gap-2">
                <span className="mt-3 text-[0.65rem] tracking-[0.15em]" style={{ color: labelColor }}>
                  {copy.member}
                </span>
                <strong className="text-[1.8rem] leading-tight">Alex Morgan</strong>
                <span className="mt-3 text-[0.65rem] tracking-[0.15em]" style={{ color: labelColor }}>
                  {copy.status}
                </span>
                <span>{copy.statusValue}</span>
              </div>
              <div
                className="mx-auto h-[55px] w-3/4 border-8 border-white"
                style={{
                  background:
                    "repeating-linear-gradient(90deg,#0f172a 0 2px,#fff 2px 4px,#0f172a 4px 5px,#fff 5px 8px)",
                }}
              />
            </div>

            <div className="mt-5 flex flex-wrap gap-4 text-xs text-slate-300">
              <label className="flex items-center gap-2">
                {copy.foreground}
                <input
                  type="color"
                  value={foreground}
                  onChange={(event) => setForeground(event.target.value)}
                  className="h-8 w-8 cursor-pointer border-0 bg-transparent"
                />
              </label>
              <label className="flex items-center gap-2">
                {copy.labelColor}
                <input
                  type="color"
                  value={labelColor}
                  onChange={(event) => setLabelColor(event.target.value)}
                  className="h-8 w-8 cursor-pointer border-0 bg-transparent"
                />
              </label>
            </div>
          </div>
        </aside>
      </div>
    </div>
  );
}

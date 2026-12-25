// Browser bootstrap for Notewell.
//
// The Rust wasm module (notewell-web, on agg-gui-web-shell) owns everything once it loads:
// canvas sizing, the frame loop, input and storage. This file only loads it, reports a boot
// failure, and, for a docs link (`?docs=`), says that the docs are loading until the app starts:
// they are fetched before there is an app to say so (notewell-web/src/served.rs, which removes
// the notice). It must NOT render any other UI beyond the canvas: every button and label of the
// app is painted by agg-gui inside the canvas.

declare const __BUILD_ID__: string;

type WasmModule = {
  default: (url?: string | URL | { module_or_path: string | URL }) => Promise<unknown>;
};

const canvas = document.getElementById("notewell-canvas") as HTMLCanvasElement;

/** The notice that the docs are loading, until the app starts or fails to. */
function loadingNotice(): HTMLElement | null {
  return document.getElementById("notewell-loading");
}

function showBootError(err: unknown): void {
  console.error("notewell: failed to boot wasm app", err);
  loadingNotice()?.remove();
  const ctx = canvas.getContext("2d");
  if (!ctx) {
    return;
  }
  canvas.width = Math.max(1, canvas.clientWidth || window.innerWidth);
  canvas.height = Math.max(1, canvas.clientHeight || window.innerHeight);
  ctx.fillStyle = "#1e1f22";
  ctx.fillRect(0, 0, canvas.width, canvas.height);
  ctx.fillStyle = "#f3f5fa";
  ctx.font = "20px sans-serif";
  ctx.fillText("Notewell failed to load.", 24, 48);
  ctx.font = "14px sans-serif";
  ctx.fillText(String((err as Error)?.message ?? err ?? ""), 24, 78);
}

async function boot(): Promise<void> {
  const v = `?v=${__BUILD_ID__}`;
  const url = new URL(`pkg/notewell_web.js${v}`, document.baseURI).href;
  const mod = (await import(/* @vite-ignore */ url)) as WasmModule;
  const wasmUrl = new URL(`pkg/notewell_web_bg.wasm${v}`, document.baseURI).href;
  await mod.default({ module_or_path: wasmUrl });
}

/**
 * Show the notice, and report an uncaught error as a boot failure while it is there: a panic
 * while the docs are fetched happens after `boot` has returned, so nothing else would show it.
 */
function showLoadingDocs(): void {
  const notice = loadingNotice();
  if (!notice) {
    return;
  }
  notice.hidden = false;
  notice.textContent = "Loading the docs\u2026";
  const onUncaught = (err: unknown): void => {
    if (loadingNotice()) {
      showBootError(err);
    }
  };
  window.addEventListener("error", (event) => onUncaught(event.error ?? event.message));
  window.addEventListener("unhandledrejection", (event) => onUncaught(event.reason));
}

if (new URLSearchParams(location.search).has("docs")) {
  showLoadingDocs();
}
void boot().catch(showBootError);

// Browser bootstrap for Notewell.
//
// The Rust wasm module (notewell-web, on agg-gui-web-shell) owns everything once it loads:
// canvas sizing, the frame loop, input and storage. This file only loads it and reports
// a boot failure. It must NOT render UI beyond the canvas: every button and label is painted by
// agg-gui inside the canvas.

declare const __BUILD_ID__: string;

type WasmModule = {
  default: (url?: string | URL | { module_or_path: string | URL }) => Promise<unknown>;
};

const canvas = document.getElementById("notewell-canvas") as HTMLCanvasElement;

function showBootError(err: unknown): void {
  console.error("notewell: failed to boot wasm app", err);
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

void boot().catch(showBootError);

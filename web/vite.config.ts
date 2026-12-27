// Vite config for the Notewell web demo.
//
// GitHub Pages serves it at https://larsbrubaker.github.io/Notewell/, so asset paths are
// relative (`./`), which works both there and under `vite dev`.
//
// The demo's sample folder is Notewell's own sources, compiled into the wasm as text
// (`notewell-core/src/samples.rs`); pictures are left out to keep the download small. Instead,
// every picture the repository tracks is copied into `public/samples/` (same relative path)
// whenever Vite starts, so `bun run dev` serves it and `bun run build` publishes it beside the
// page, where the wasm fetches it when a Markdown file shows it
// (`notewell_core::samples::published_sample_url`). The copy is build output, ignored by git.
import { execFileSync } from "node:child_process";
import { cpSync, mkdirSync, rmSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { defineConfig } from "vite";

/** The folder below `public/` the pictures go to (`PUBLISHED_SAMPLES` in samples.rs). */
const SAMPLES_DIR = "samples";

/** Picture extensions published (`PICTURE_EXTENSIONS` in samples.rs). */
const PICTURE_EXTENSIONS = ["png", "jpg", "jpeg", "gif", "svg", "webp", "bmp", "ico", "tga"];

const webDir = dirname(fileURLToPath(import.meta.url));
const repoRoot = join(webDir, "..");

/**
 * Copy every git-tracked picture outside `web/` into `public/samples/`, replacing the last copy.
 * Never fails the dev server or the build: without git (or outside a checkout) the demo's
 * pictures stay placeholders, and a tracked file deleted from the working tree is skipped.
 */
function copySamplePictures(): void {
  let listed: string;
  try {
    listed = execFileSync("git", ["ls-files", "-z"], {
      cwd: repoRoot,
      encoding: "utf8",
      stdio: ["ignore", "pipe", "pipe"],
    });
  } catch (err) {
    console.warn(`notewell: not copying sample pictures (git ls-files failed: ${String(err)})`);
    return;
  }
  const pictures = listed
    .split("\0")
    .filter((path) => path !== "" && !path.startsWith("web/"))
    .filter((path) => {
      const dot = path.lastIndexOf(".");
      return dot >= 0 && PICTURE_EXTENSIONS.includes(path.slice(dot + 1).toLowerCase());
    });
  const out = join(webDir, "public", SAMPLES_DIR);
  rmSync(out, { recursive: true, force: true });
  for (const path of pictures) {
    const target = join(out, path);
    try {
      mkdirSync(dirname(target), { recursive: true });
      cpSync(join(repoRoot, path), target);
    } catch (err) {
      console.warn(`notewell: skipping sample picture ${path}: ${String(err)}`);
    }
  }
}

export default defineConfig(() => {
  copySamplePictures();
  return {
    base: "./",
    // Stamped into the bundle and appended to the wasm-pack asset URLs in main.ts: the pkg/
    // files keep stable names, so without this a browser keeps a stale cached wasm after a
    // deploy.
    define: {
      __BUILD_ID__: JSON.stringify(Date.now().toString(36)),
    },
  };
});

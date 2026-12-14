#!/usr/bin/env node
// Records the README's demo: the real frontend (Vite) in headless Chromium, driven key
// by key over the DevTools protocol, against the real backend (src-tauri's demo_bridge,
// over loopback HTTP) and a repository made by scripts/make-demo-repo.sh. Each step is
// a still held for as long as the viewer needs to read it; ffmpeg joins them into
// docs/images/demo.gif (for the README) and docs/images/demo.mp4.
//
//   node scripts/record-demo.mjs [--out <dir>] [--frames <dir>]
//
// Needs cargo, chromium (CHROME_BIN overrides) and ffmpeg. Nothing outside a temporary
// directory and the output files is written.
import { spawn, execFileSync } from "node:child_process";
import { existsSync } from "node:fs";
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { createServer as createNetServer } from "node:net";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { createServer } from "vite";

const root = fileURLToPath(new URL("../", import.meta.url));
const option = (name, fallback) => {
  const at = process.argv.indexOf(name);
  return at > 0 ? resolve(process.argv[at + 1]) : fallback;
};
const outDir = option("--out", join(root, "docs/images"));
const keepFrames = option("--frames", null);

/** The page's size in CSS pixels; frames are captured at twice that. */
const WIDTH = 1280;
const HEIGHT = 800;
const SCALE = 2;
/** The app's base text size (`--fs`, 16px by default), one step up from the default. */
const TEXT_SIZE = 18;

const sleep = (ms) => new Promise((done) => setTimeout(done, ms));

async function freePort() {
  const server = createNetServer();
  await new Promise((done) => server.listen(0, "127.0.0.1", done));
  const { port } = server.address();
  await new Promise((done) => server.close(done));
  return port;
}

/** Spawn a process in its own group, so stopping it stops whatever it started. */
function launch(command, args, options = {}) {
  const child = spawn(command, args, { detached: true, ...options });
  child.stop = () => {
    if (child.exitCode !== null || child.signalCode !== null) return;
    try { process.kill(-child.pid, "SIGTERM"); } catch { /* already gone */ }
  };
  return child;
}

function waitForOutput(child, pattern, what, limit = 600_000) {
  return new Promise((done, fail) => {
    let seen = "";
    const timer = setTimeout(() => fail(new Error(`${what} did not start:\n${seen}`)), limit);
    const read = (chunk) => {
      seen = (seen + chunk).slice(-8000);
      if (pattern.test(seen)) { clearTimeout(timer); done(); }
    };
    child.stdout?.on("data", read);
    child.stderr?.on("data", read);
    child.once("exit", (code) => { clearTimeout(timer); fail(new Error(`${what} exited (${code}):\n${seen}`)); });
  });
}

/** A DevTools protocol connection to one page. */
class Page {
  static async connect(url) {
    const page = new Page(new WebSocket(url));
    await new Promise((done, fail) => { page.ws.onopen = done; page.ws.onerror = fail; });
    return page;
  }
  constructor(ws) {
    this.ws = ws;
    this.seq = 0;
    this.pending = new Map();
    ws.onmessage = (event) => {
      const message = JSON.parse(event.data);
      const waiting = this.pending.get(message.id);
      if (!waiting) return;
      this.pending.delete(message.id);
      if (message.error) waiting.fail(new Error(`${waiting.method}: ${message.error.message}`));
      else waiting.done(message.result);
    };
  }
  send(method, params = {}) {
    const id = ++this.seq;
    this.ws.send(JSON.stringify({ id, method, params }));
    return new Promise((done, fail) => this.pending.set(id, { done, fail, method }));
  }
  /** Evaluate `fn(...args)` in the page, awaiting a returned promise. */
  async eval(fn, ...args) {
    const { result, exceptionDetails } = await this.send("Runtime.evaluate", {
      expression: `(${fn})(...${JSON.stringify(args)})`,
      awaitPromise: true,
      returnByValue: true,
    });
    if (exceptionDetails) {
      throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text);
    }
    return result.value;
  }
}

// --- Keys, in the app's own Emacs notation ----------------------------------------------

const NAMED = {
  RET: { key: "Enter", code: "Enter", keyCode: 13, text: "\r" },
  ESC: { key: "Escape", code: "Escape", keyCode: 27 },
  TAB: { key: "Tab", code: "Tab", keyCode: 9 },
  SPC: { key: " ", code: "Space", keyCode: 32, text: " " },
  DEL: { key: "Backspace", code: "Backspace", keyCode: 8 },
  "<down>": { key: "ArrowDown", code: "ArrowDown", keyCode: 40 },
  "<up>": { key: "ArrowUp", code: "ArrowUp", keyCode: 38 },
};
const PUNCTUATION = {
  ".": ["Period", 190], ",": ["Comma", 188], "/": ["Slash", 191], ";": ["Semicolon", 186],
  "'": ["Quote", 222], "-": ["Minus", 189], "=": ["Equal", 187], "[": ["BracketLeft", 219],
  "]": ["BracketRight", 221], "`": ["Backquote", 192], "\\": ["Backslash", 220],
};
const SHIFTED = {
  "?": "/", ":": ";", '"': "'", _: "-", "+": "=", "{": "[", "}": "]", "~": "`", "|": "\\",
  "!": "1", "@": "2", "#": "3", $: "4", "%": "5", "^": "6", "&": "7", "*": "8", "(": "9", ")": "0",
  "<": ",", ">": ".",
};

function keyEvent(chord) {
  let modifiers = 0;
  let rest = chord;
  for (;;) {
    if (rest.startsWith("C-") && rest.length > 2) { modifiers |= 2; rest = rest.slice(2); }
    else if (rest.startsWith("M-") && rest.length > 2) { modifiers |= 1; rest = rest.slice(2); }
    else break;
  }
  let event;
  if (NAMED[rest]) event = { ...NAMED[rest] };
  else if (rest.length === 1) {
    const base = SHIFTED[rest] ?? rest;
    const shifted = rest in SHIFTED || (rest !== rest.toLowerCase());
    if (shifted) modifiers |= 8;
    const lower = base.toLowerCase();
    const [code, keyCode] = /[a-z]/.test(lower)
      ? [`Key${lower.toUpperCase()}`, lower.toUpperCase().charCodeAt(0)]
      : /[0-9]/.test(lower) ? [`Digit${lower}`, lower.charCodeAt(0)]
      : PUNCTUATION[lower] ?? ["", 0];
    event = { key: rest, code, keyCode, text: rest };
  } else throw new Error(`unknown key ${chord}`);
  // A chord with Ctrl or Alt types nothing.
  if (modifiers & 3) delete event.text;
  return { ...event, modifiers };
}

async function pressChord(page, chord) {
  const { key, code, keyCode, text, modifiers } = keyEvent(chord);
  // Chromium never delivers C-c and C-x sent over the protocol to the app's page (other
  // Ctrl chords it does): those are dispatched in the page, where the app reads them
  // all the same.
  if (modifiers === 2 && (key === "c" || key === "x")) {
    await page.eval((key, code, keyCode) => {
      const target = document.activeElement ?? document.body;
      for (const type of ["keydown", "keyup"]) {
        target.dispatchEvent(new KeyboardEvent(type, {
          key, code, keyCode, ctrlKey: true, bubbles: true, cancelable: true, composed: true,
        }));
      }
    }, key, code, keyCode);
    return;
  }
  const common = { key, code, modifiers, windowsVirtualKeyCode: keyCode, nativeVirtualKeyCode: keyCode };
  await page.send("Input.dispatchKeyEvent", { type: text ? "keyDown" : "rawKeyDown", text, unmodifiedText: text, ...common });
  await page.send("Input.dispatchKeyEvent", { type: "keyUp", ...common });
}

// --- The overlay: which keys were pressed, and what they did ---------------------------

const OVERLAY = String.raw`
#demo-keys {
  position: fixed; z-index: 2147483647; right: 18px; bottom: 74px;
  display: flex; align-items: center; gap: 10px;
  padding: 9px 14px; border-radius: 10px;
  background: rgba(16, 16, 16, 0.92); border: 1px solid rgba(255, 221, 51, 0.55);
  box-shadow: 0 8px 28px rgba(0, 0, 0, 0.55);
  font: 600 15px/1.2 var(--mono, monospace); color: #e4e4ef;
  pointer-events: none; transition: none;
}
#demo-keys[hidden] { display: none; }
#demo-keys kbd {
  font: inherit; color: #181818; background: #ffdd33;
  padding: 3px 8px; border-radius: 6px; min-width: 1ch; text-align: center;
}
#demo-keys span { font-weight: 500; color: #e4e4ef; }
`;

async function installOverlay(page) {
  await page.eval((css) => {
    const style = document.createElement("style");
    style.textContent = css;
    document.head.append(style);
    const box = document.createElement("div");
    box.id = "demo-keys";
    box.hidden = true;
    document.body.append(box);
  }, OVERLAY);
}

async function caption(page, keys, label) {
  await page.eval((keys, label) => {
    const box = document.getElementById("demo-keys");
    box.replaceChildren();
    if (!keys && !label) { box.hidden = true; return; }
    box.hidden = false;
    for (const key of keys ? keys.split(" ") : []) {
      const kbd = document.createElement("kbd");
      kbd.textContent = key;
      box.append(kbd);
    }
    if (label) {
      const span = document.createElement("span");
      span.textContent = label;
      box.append(span);
    }
  }, keys, label);
}

/** Show `text`, a file the app wrote, in a panel over the app (dimmed). */
async function showFile(page, title, text) {
  await page.eval((title, text) => {
    const shade = document.createElement("div");
    shade.id = "demo-file";
    shade.style.cssText = "position:fixed;inset:0;z-index:2147483646;background:rgba(0,0,0,.62);display:flex;align-items:center;justify-content:center";
    const panel = document.createElement("div");
    panel.style.cssText = "width:min(1000px,86vw);max-height:84vh;overflow:hidden;background:var(--bg-0,#181818);border:1px solid rgba(255,221,51,.55);border-radius:10px;box-shadow:0 12px 40px rgba(0,0,0,.6);display:flex;flex-direction:column";
    const head = document.createElement("div");
    head.textContent = title;
    head.style.cssText = "padding:10px 16px;font:500 var(--fs-ui,14px)/1.3 var(--mono,monospace);color:var(--fg-dim,#aaa);background:var(--bg-1,#222);border-bottom:1px solid rgba(255,255,255,.08)";
    const body = document.createElement("pre");
    body.textContent = text;
    body.style.cssText = "margin:0;padding:14px 18px;font:var(--fs-ui,14px)/1.45 var(--mono,monospace);color:var(--fg,#e4e4ef);white-space:pre-wrap;overflow:hidden";
    panel.append(head, body);
    shade.append(panel);
    document.body.append(shade);
  }, title, text);
}

// --- Recording --------------------------------------------------------------------------

class Recorder {
  constructor(page, dir) {
    this.page = page;
    this.dir = dir;
    this.frames = [];
  }
  /** Let the app settle: React effects, focus, layout, two painted frames. */
  async settle(ms = 120) {
    await sleep(ms);
    await this.page.eval(() => new Promise((done) =>
      requestAnimationFrame(() => requestAnimationFrame(() => done()))));
  }
  /** Capture the page as it is now, shown for `seconds`. */
  async still(seconds) {
    const { data } = await this.page.send("Page.captureScreenshot", { format: "png" });
    const file = join(this.dir, `frame-${String(this.frames.length).padStart(4, "0")}.png`);
    await writeFile(file, Buffer.from(data, "base64"));
    this.frames.push({ file, seconds });
  }
  /** Press `keys` (space-separated chords) and hold the result for `seconds`. */
  async keys(keys, seconds = 0.6, { wait = 120 } = {}) {
    for (const chord of keys.split(" ")) {
      await pressChord(this.page, chord);
      await this.settle(wait);
    }
    await this.still(seconds);
  }
  /** Type `text` a few characters per frame, as a person would. */
  async type(text, { perFrame = 2, seconds = 0.07 } = {}) {
    const chars = [...text];
    for (let i = 0; i < chars.length; i++) {
      await pressChord(this.page, chars[i] === " " ? "SPC" : chars[i]);
      if ((i + 1) % perFrame === 0 || i === chars.length - 1) {
        await this.settle(25);
        await this.still(seconds);
      }
    }
  }
  /** Show a key (and what it does) before pressing it, then the result. */
  async step(keys, label, { before = 0.7, after = 1.2, wait, show = keys } = {}) {
    await caption(this.page, show, label);
    await this.settle(20);
    await this.still(before);
    await this.keys(keys, after, { wait });
  }
  async waitFor(fn, what, ...args) {
    const limit = Date.now() + 20_000;
    while (Date.now() < limit) {
      if (await this.page.eval(fn, ...args)) return;
      await sleep(50);
    }
    throw new Error(`timed out waiting for ${what}`);
  }
}

/** ffmpeg's concat list: each still for its duration (the last one listed twice). */
async function concatList(frames, dir) {
  const lines = frames.flatMap(({ file, seconds }) => [`file '${file}'`, `duration ${seconds.toFixed(3)}`]);
  lines.push(`file '${frames.at(-1).file}'`);
  const list = join(dir, "frames.txt");
  await writeFile(list, `${lines.join("\n")}\n`);
  return list;
}

function ffmpeg(args) {
  execFileSync("ffmpeg", ["-hide_banner", "-loglevel", "error", "-y", ...args], { stdio: "inherit" });
}

async function encode(frames, dir) {
  const list = await concatList(frames, dir);
  await mkdir(outDir, { recursive: true });
  const mp4 = join(outDir, "demo.mp4");
  const gif = join(outDir, "demo.gif");
  const total = frames.reduce((sum, { seconds }) => sum + seconds, 0);
  ffmpeg([
    "-f", "concat", "-safe", "0", "-i", list, "-t", total.toFixed(3),
    "-vf", "fps=30,scale=1920:-2:flags=lanczos,format=yuv420p",
    "-c:v", "libx264", "-preset", "slow", "-crf", "18", "-tune", "stillimage",
    "-movflags", "+faststart", mp4,
  ]);
  // One palette for the whole film; frames are kept at their own durations.
  ffmpeg([
    "-f", "concat", "-safe", "0", "-i", list,
    "-vf", `scale=${WIDTH}:-1:flags=lanczos,split[a][b];[a]palettegen=max_colors=256:stats_mode=full[p];[b][p]paletteuse=dither=none:diff_mode=rectangle`,
    "-fps_mode", "passthrough", gif,
  ]);
  return { mp4, gif };
}

// --- The scene ---------------------------------------------------------------------------

async function scene(rec, page, repo) {
  await caption(page, "", "The commits an agent's branch added");
  await rec.settle(20);
  await rec.still(2);
  await rec.step("j", "next commit", { before: 0.5, after: 0.5 });
  await rec.step("RET", "review this commit", { wait: 500, after: 1.6 });

  // Review whole files and single hunks: each moves to Reviewed.
  await rec.step("] f", "next file", { before: 0.5, after: 0.5 });
  await rec.step("TAB", "unfold", { before: 0.5, after: 1.3 });
  await rec.step("r", "mark reviewed", { wait: 300, after: 1.5 });
  await rec.step("TAB", "unfold", { before: 0.5, after: 1.2 });
  await rec.step("j", "first hunk", { before: 0.4, after: 0.5 });
  await rec.step("r", "mark reviewed", { wait: 300, after: 1.5 });

  // A bug: select its lines and leave a note for the agent.
  await rec.step("1 5 j", "down to the bug", { show: "15j", before: 0.6, after: 0.9 });
  await rec.step("v j j j", "select the lines", { before: 0.5, after: 1.0 });
  await rec.step("M-x", "leave a note", { before: 0.5, after: 0.3 });
  await caption(page, "M-x note", "leave a note");
  await rec.type("note");
  await rec.keys("RET", 0.5, { wait: 400 });
  await caption(page, "", "what to fix, in Markdown");
  await rec.type("Tax the discounted amount (`sub - discount`), not `sub`: with WELCOME10 the customer still pays tax on the full price.", { perFrame: 3, seconds: 0.045 });
  await rec.still(1.0);
  await rec.step("C-c C-c", "save: the hunk is flagged, with its note", { wait: 400, after: 1.6 });
  await rec.step("C-e C-e C-e C-e", "scroll", { show: "C-e ×4", before: 0.4, after: 1.6, wait: 60 });

  // Read it in the file, and follow a call to its definition.
  await rec.step("RET", "open the file", { wait: 600, after: 1.8 });
  await caption(page, "/discountAmount", "vim search");
  await rec.keys("/", 0.3);
  await rec.type("discountAmount", { perFrame: 3, seconds: 0.045 });
  await rec.keys("RET", 0.9);
  await rec.step("M-.", "go to definition", { wait: 800, after: 2.0 });
  await rec.step("M-,", "back", { wait: 400, after: 1.0 });

  // The commits again: progress is kept, and the notes go to the agent.
  await rec.step("q", "back to the diff", { before: 0.5, after: 0.9, wait: 300 });
  await rec.step("q", "back to the commits: progress is kept", { before: 0.5, wait: 600, after: 2.0 });
  await rec.step("M-x", "export the notes", { before: 0.5, after: 0.3 });
  await caption(page, "M-x export", "export the notes");
  await rec.type("export");
  await rec.keys("RET", 1.4, { wait: 500 });

  // The export, from the commit's heading to its note (past the preamble and message).
  const path = ".review-me/notes/branches/agent/discount-codes.md";
  const lines = (await readFile(join(repo, path), "utf8")).split("\n");
  const commit = lines.findIndex((line) => line.startsWith("## "));
  const file = lines.findIndex((line) => line.startsWith("### `"));
  if (commit < 0 || file < commit) throw new Error(`unexpected export:\n${lines.join("\n")}`);
  await showFile(page, path, [lines[commit], "…", "", ...lines.slice(file)].join("\n").trimEnd());
  await caption(page, "", "what the agent gets: each note, with the code it's about");
  await rec.settle(20);
  await rec.still(5);
}

// --- Setup and teardown -----------------------------------------------------------------

async function main() {
  const work = await mkdtemp(join(tmpdir(), "review-me-demo-"));
  const repo = join(work, "shop-checkout");
  const frameDir = keepFrames ?? join(work, "frames");
  await mkdir(frameDir, { recursive: true });
  let bridge, vite, browser;
  const bridgePort = await freePort();
  try {
    execFileSync(join(root, "scripts/make-demo-repo.sh"), [repo], { stdio: "ignore" });

    console.log("building and starting the backend bridge…");
    bridge = launch("cargo", ["test", "--locked", "--lib", "demo_bridge", "--", "--ignored", "--nocapture"], {
      cwd: join(root, "src-tauri"),
      env: { ...process.env, REVIEW_ME_DEMO_PORT: String(bridgePort) },
      stdio: ["ignore", "pipe", "pipe"],
    });
    await waitForOutput(bridge, /demo bridge listening/, "the backend bridge");
    bridge.stderr.on("data", (chunk) => process.stderr.write(chunk));

    vite = await createServer({
      root,
      configFile: join(root, "vite.config.ts"),
      logLevel: "warn",
      // Only the app's own imports: the xref sample checkouts would be scanned too.
      optimizeDeps: { entries: ["index.html"] },
      server: {
        port: await freePort(),
        strictPort: true,
        hmr: false,
        watch: null,
        proxy: { "/__review-me-ipc": { target: `http://127.0.0.1:${bridgePort}`, rewrite: () => "/" } },
      },
      plugins: [{
        name: "review-me-demo-ipc",
        transformIndexHtml: () => [{
          tag: "script",
          injectTo: "head-prepend",
          children: `window.__TAURI_INTERNALS__ = { invoke: async (cmd, args = {}) => {
            const response = await fetch("/__review-me-ipc", { method: "POST", body: JSON.stringify({ cmd, args }) });
            const reply = await response.json();
            if ("err" in reply) throw reply.err;
            return reply.ok;
          } };`,
        }],
      }],
    });
    await vite.listen();
    const appUrl = vite.resolvedUrls.local[0];

    const profile = join(work, "profile");
    browser = launch(process.env.CHROME_BIN || "chromium", [
      "--headless", "--no-sandbox", "--disable-gpu", "--disable-dev-shm-usage",
      "--no-first-run", "--no-default-browser-check", "--disable-background-networking",
      "--hide-scrollbars", "--force-color-profile=srgb", "--font-render-hinting=none",
      "--remote-debugging-port=0", `--user-data-dir=${profile}`, "about:blank",
    ], { stdio: ["ignore", "ignore", "pipe"] });
    const portFile = join(profile, "DevToolsActivePort");
    for (let i = 0; !existsSync(portFile); i++) {
      if (i > 600) throw new Error("Chromium did not start");
      await sleep(100);
    }
    await sleep(100);
    const [devtoolsPort] = (await readFile(portFile, "utf8")).split("\n");
    const targets = await (await fetch(`http://127.0.0.1:${devtoolsPort}/json/list`)).json();
    const page = await Page.connect(targets.find((t) => t.type === "page").webSocketDebuggerUrl);
    await page.send("Page.enable");
    await page.send("Runtime.enable");
    await page.send("Emulation.setDeviceMetricsOverride", { width: WIDTH, height: HEIGHT, deviceScaleFactor: SCALE, mobile: false });
    await page.send("Emulation.setFocusEmulationEnabled", { enabled: true });
    // The app's own text size preference (`C-x C-=`), so the code reads at README size.
    await page.send("Page.addScriptToEvaluateOnNewDocument", {
      source: `localStorage.setItem("review-me.text-size", "${TEXT_SIZE}");`,
    });
    await page.send("Page.navigate", { url: appUrl });

    const rec = new Recorder(page, frameDir);
    await rec.waitFor(() => !!document.querySelector(".app-shell"), "the app");
    await installOverlay(page);
    await page.eval(async (path) => {
      const { openRepoByPath } = await import("/src/lib/open-repo.ts");
      await openRepoByPath(path);
    }, repo);
    await rec.settle(400);

    await scene(rec, page, repo);

    const total = rec.frames.reduce((sum, f) => sum + f.seconds, 0);
    console.log(`${rec.frames.length} frames, ${total.toFixed(1)} s; encoding…`);
    const { mp4, gif } = await encode(rec.frames, work);
    for (const file of [gif, mp4]) {
      const { size } = await import("node:fs").then((fs) => fs.statSync(file));
      console.log(`${file}: ${(size / 1024 / 1024).toFixed(1)} MB`);
    }
  } finally {
    browser?.stop();
    await vite?.close();
    if (bridge && bridge.exitCode === null) {
      await fetch(`http://127.0.0.1:${bridgePort}/`, { method: "POST", body: '{"cmd":"__shutdown"}' }).catch(() => {});
      await sleep(200);
      bridge.stop();
    }
    await rm(work, { recursive: true, force: true, maxRetries: 3 });
  }
}

await main();

// Installs the launcher, lets it update itself as a player would, and looks
// whether the module beside it is the one of the newer installer, which has the
// files of `extra/opentrack`. Changes this Windows account, so
// it is meant for a computer that is thrown away. Needs an administrator.
//
// Usage: node scripts/check-update.mjs INSTALLER NEWER_INSTALLER NEWER_VERSION
import { execFileSync, spawn, spawnSync } from "node:child_process";
import { cpSync, createReadStream, mkdirSync, mkdtempSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { fileURLToPath } from "node:url";

const root = dirname(dirname(fileURLToPath(import.meta.url)));
const [installer, newer, version] = process.argv.slice(2);
const work = mkdtempSync(join(tmpdir(), "update-"));
const DEBUG_PORT = 9222;
const folder = join(process.env.LOCALAPPDATA, "OpenTrack");
const program = join(folder, "opentrack-launcher.exe");

function check(isRight, text) {
  if (!isRight) throw new Error(`not true: ${text}`);
  console.log(`ok: ${text}`);
}

const powershell = (command) =>
  execFileSync("powershell", ["-NoProfile", "-Command", command], { encoding: "utf8" }).trim();
const installed = () => powershell(`(Get-Item '${program}').VersionInfo.ProductVersion`);
const running = () => powershell("@(Get-Process opentrack-launcher -ErrorAction SilentlyContinue).Count");

// A key that is thrown away signs the newer installer.
const tauri = join(root, "node_modules", "@tauri-apps", "cli", "tauri.js");
const key = join(work, "key");
const sign = (...args) => {
  const { status, stderr } = spawnSync(process.execPath, [tauri, "signer", ...args], { encoding: "utf8" });
  if (status !== 0) throw new Error(stderr);
};
sign("generate", "--ci", "--password", "test", "--write-keys", key);
sign("sign", "--private-key-path", key, "--password", "test", "--app-version", version, newer);

let latest = "";
const server = createServer((request, response) => {
  if (request.url === "/latest.json") return response.end(latest);
  response.setHeader("content-length", statSync(newer).size);
  createReadStream(newer).pipe(response);
});
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const site = `http://127.0.0.1:${server.address().port}`;

const brand = join(work, "brand");
cpSync(join(root, "brand"), brand, { recursive: true });
const file = join(brand, "brand.json");
const updates = { from: `${site}/latest.json`, key: readFileSync(`${key}.pub`, "utf8").trim() };
writeFileSync(file, JSON.stringify({ ...JSON.parse(readFileSync(file, "utf8")), updates }));
const args = [join(root, "scripts", "latest.mjs"), version, newer, `${site}/setup.exe`, file];
const right = JSON.parse(execFileSync(process.execPath, args, { encoding: "utf8" }));

check(spawnSync(installer, ["/S"]).status === 0, "the launcher is installed");
const before = installed();
// As if the player had got an older module by hand.
const module = join(folder, "opentrack");
const files = readdirSync(join(root, "extra", "opentrack"));
mkdirSync(module, { recursive: true });
for (const file of files) writeFileSync(join(module, file), "an older module");

// WebView2 takes no notice of the variable with the same meaning here.
const POLICY = "HKLM:\\Software\\Policies\\Microsoft\\Edge\\WebView2\\AdditionalBrowserArguments";
powershell(
  `New-Item -Force '${POLICY}' | Out-Null; ` +
    `Set-ItemProperty '${POLICY}' 'opentrack-launcher.exe' '--remote-debugging-port=${DEBUG_PORT}'`,
);
spawn(program, { detached: true, stdio: "ignore", env: { ...process.env, CRUSTLINE_BRAND: brand } }).unref();

/** Runs an expression in the page of the launcher. */
async function page() {
  for (let attempt = 0; attempt < 60; attempt++) {
    const pages = await fetch(`http://127.0.0.1:${DEBUG_PORT}/json`).then((answer) => answer.json(), () => []);
    const found = pages.find(({ type, url }) => type === "page" && url.startsWith("http://tauri.localhost"));
    if (found) {
      const socket = new WebSocket(found.webSocketDebuggerUrl);
      await new Promise((resolve, reject) => Object.assign(socket, { onopen: resolve, onerror: reject }));
      return socket;
    }
    await sleep(1000);
  }
  throw new Error("the launcher has not opened its window");
}
const socket = await page();
let last = 0;
function run(expression) {
  const id = ++last;
  return new Promise((resolve) => {
    socket.addEventListener("message", ({ data }) => {
      const answer = JSON.parse(data);
      if (answer.id === id) resolve(answer.result?.result?.value);
    });
    socket.send(JSON.stringify({ id, method: "Runtime.evaluate", params: { expression, awaitPromise: true, returnByValue: true } }));
  });
}
const call = (command, args = "{}") =>
  run(`window.__TAURI_INTERNALS__.invoke("${command}", ${args}).then((value) => ({ value }), (problem) => ({ problem }))`);
// The window is there a moment before its page is.
for (let attempt = 0; !(await run("Boolean(window.__TAURI_INTERNALS__)")); attempt++) {
  if (attempt === 60) throw new Error("the page of the launcher has not started");
  await sleep(500);
}
// As a site would open it. Windows starts another launcher, which passes the link on.
const { scheme } = JSON.parse(readFileSync(file, "utf8"));
const heard = "window.__TAURI_INTERNALS__.transformCallback(() => { window.hasHeard = true; })";
await call("plugin:event|listen", `{ event: "wanted", target: { kind: "Any" }, handler: ${heard} }`);
powershell(`Start-Process '${scheme}://server/${"0a".repeat(32)}'`);
let hasHeard = false;
for (let attempt = 0; attempt < 40 && !hasHeard; attempt++) {
  await sleep(500);
  hasHeard = await run("Boolean(window.hasHeard)");
}
check(hasHeard, "the page hears of a link that a site has opened");
for (let attempt = 0; attempt < 20 && running() !== "1"; attempt++) await sleep(500);
check(running() === "1", "the link has left only one launcher");

// What `Channel` of @tauri-apps/api turns into.
const INSTALL = "{ onProgress: `__CHANNEL__:${window.__TAURI_INTERNALS__.transformCallback(() => {})}` }";

latest = JSON.stringify({ ...right, version: before });
const same = await call("new_launcher");
check(same.value === null, `the same version is no update: ${JSON.stringify(same)}`);

// The site claims more than the owner has signed.
latest = JSON.stringify({ ...right, version: "100.0.0" });
const claimed = await call("new_launcher");
check(claimed.value?.version === "100.0.0", `a newer version is found: ${JSON.stringify(claimed)}`);
const refused = await call("install_launcher", INSTALL);
check(refused.problem?.code === "update_failed", `another version than the signed one is refused: ${refused.problem?.detail}`);
check(installed() === before, "nothing was installed");

latest = JSON.stringify(right);
check((await call("new_launcher")).value?.version === version, `version ${version} is found`);
// The launcher ends before it answers, unless something is wrong.
let answer = "no answer";
void call("install_launcher", INSTALL).then((value) => (answer = JSON.stringify(value)));
for (let attempt = 0; attempt < 90 && installed() !== version; attempt++) await sleep(1000);
if (installed() !== version) {
  console.log(`install_launcher: ${answer}`);
  console.log(powershell("Get-Process | Where-Object Path -Like '*Temp*' | Format-Table Name, Id, StartTime, Path | Out-String -Width 300"));
  console.log(`launchers that run: ${running()}`);
}
check(installed() === version, `version ${version} is installed`);
// The installer writes the program first, and may still hold the files of the module.
function isNew(file) {
  try {
    return readFileSync(join(module, file)).equals(readFileSync(join(root, "extra", "opentrack", file)));
  } catch {
    return false;
  }
}
for (const file of files) {
  for (let attempt = 0; attempt < 60 && !isNew(file); attempt++) await sleep(1000);
  check(isNew(file), `${file} is the one of the newer installer`);
}
for (let attempt = 0; attempt < 30 && running() === "0"; attempt++) await sleep(1000);
check(running() === "1", "the launcher has opened again");
powershell("Stop-Process -Name opentrack-launcher");
process.exit();

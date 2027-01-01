// Builds the installer with the name, the identifier and the icon of the brand.
//
// Usage: npm run build -- [options of `tauri build`]
import { spawnSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = dirname(dirname(fileURLToPath(import.meta.url)));
const brand = JSON.parse(readFileSync(join(root, "brand", "brand.json"), "utf8"));
const options = process.argv.slice(2);
const target = options.includes("--target") ? options[options.indexOf("--target") + 1] : null;
const isForWindows = target ? target.includes("windows") : process.platform === "win32";
const tauri = join(root, "node_modules", "@tauri-apps", "cli", "tauri.js");

function run(...args) {
  const { status, error } = spawnSync(process.execPath, [tauri, ...args], { cwd: root, stdio: "inherit" });
  if (error) throw error;
  if (status !== 0) process.exit(status ?? 1);
}

/**
 * Builds the service that holds the player, from the same revision of
 * crustline-core as the engine. The launcher installs it on the first start.
 */
function service() {
  const manifest = readFileSync(join(root, "Cargo.toml"), "utf8");
  const [, url, revision] = /^crustline-chip = \{ git = "(.*)", rev = "(\w+)" \}/m.exec(manifest);
  const place = join(root, "target", "service");
  const { status, error } = spawnSync(
    "cargo",
    ["install", "--locked", "--force", "--git", url, "--rev", revision, "--root", place, "crustline-chip", ...(target ? ["--target", target] : [])],
    // Players may lack the C runtime.
    { cwd: root, stdio: "inherit", env: { ...process.env, RUSTFLAGS: "-C target-feature=+crt-static" } },
  );
  if (error) throw error;
  if (status !== 0) process.exit(status ?? 1);
  // As seen from src-tauri.
  return "../target/service/bin/crustline-chip.exe";
}

// Square, at least 512 pixels wide, PNG or SVG.
const icon = ["icon.svg", "icon.png"].map((name) => join(root, "brand", name)).find(existsSync);
if (icon) run("icon", icon, "--output", join(root, "src-tauri", "icons"));

/** Everything in the folder `extra` is installed beside the launcher, such as a starter. */
function extra() {
  const folder = join(root, "extra");
  if (!existsSync(folder)) return {};
  const entries = readdirSync(folder, { withFileTypes: true });
  return Object.fromEntries(
    entries.map((entry) => {
      const name = entry.isDirectory() ? `${entry.name}/` : entry.name;
      return [`../extra/${name}`, name];
    }),
  );
}

const resources = { ...extra(), ...(isForWindows && { [service()]: "crustline-chip.exe" }) };
const config = {
  productName: brand.name,
  identifier: brand.id,
  bundle: { resources },
  // The installer registers it. No plugin is needed, because the link comes as an argument.
  ...(brand.scheme && { plugins: { "deep-link": { desktop: { schemes: [brand.scheme] } } } }),
};
run("build", "--config", JSON.stringify(config), ...options);

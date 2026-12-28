// Prints the file `latest.json`, in which launchers find a newer version, and
// stops if the brand of this repository would refuse the signature.
//
// Usage: node scripts/latest.mjs VERSION INSTALLER ADDRESS [BRAND]
//
// INSTALLER is on this computer, with its signature beside it. ADDRESS is where
// players get it.
import { createHash, createPublicKey, verify } from "node:crypto";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = dirname(dirname(fileURLToPath(import.meta.url)));
const [version, installer, url, brand = join(root, "brand", "brand.json")] = process.argv.slice(2);
const signature = readFileSync(`${installer}.sig`, "utf8").trim();
const { updates } = JSON.parse(readFileSync(brand, "utf8"));
if (!updates) throw new Error('"updates" is missing in brand.json');

/** The lines of a file of minisign, which Tauri packs into base64. */
const lines = (packed) => Buffer.from(packed, "base64").toString().split("\n");
const bytes = (line) => Buffer.from(line, "base64");

// Two letters for the kind, eight bytes for the name of the key, and the rest.
const key = bytes(lines(updates.key)[1]);
const [, first, comment, second] = lines(signature);
const signed = bytes(first);
if (signed.subarray(0, 2).toString() !== "ED") throw new Error("the signature is of another kind");
const spki = Buffer.concat([Buffer.from("302a300506032b6570032100", "hex"), key.subarray(10)]);
const owner = createPublicKey({ key: spki, format: "der", type: "spki" });
const digest = createHash("blake2b512").update(readFileSync(installer)).digest();
const note = comment.replace("trusted comment: ", "");
const isGenuine =
  key.subarray(2, 10).equals(signed.subarray(2, 10)) &&
  verify(null, digest, owner, signed.subarray(10)) &&
  verify(null, Buffer.concat([signed.subarray(10), Buffer.from(note)]), owner, bytes(second));
if (!isGenuine) throw new Error('the signature does not fit "updates": "key" in brand.json');
if (!note.split("\t").includes(`version:${version}`)) throw new Error(`the signature is not for ${version}`);

const latest = {
  version,
  pub_date: new Date().toISOString(),
  platforms: { "windows-x86_64": { signature, url } },
};
console.log(JSON.stringify(latest, null, 2));

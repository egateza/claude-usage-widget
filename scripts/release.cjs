// Collects the signed Windows bundles into target/release/upload/ and writes
// latest.json, the manifest the in-app updater reads from the newest GitHub
// release. Run after a signed build (see README, "Releasing"):
//   node scripts/release.cjs
// then upload everything in target/release/upload/ to the release vX.Y.Z.
const fs = require("fs");
const path = require("path");

const root = path.join(__dirname, "..");
const REPO = "egateza/claude-usage-widget";
const conf = JSON.parse(fs.readFileSync(path.join(root, "src-tauri/tauri.conf.json"), "utf8"));
const changelog = JSON.parse(fs.readFileSync(path.join(root, "changelog.json"), "utf8"));
const version = conf.version;
const bundle = path.join(root, "target/release/bundle");
const out = path.join(root, "target/release/upload");

if (!changelog[version]) throw new Error(`changelog.json has no entry for ${version}`);

/** GitHub turns spaces in asset names into dots; use those names from the start. */
const assetName = (file) => path.basename(file).replace(/ /g, ".");

function find(dir, suffix) {
  const full = path.join(bundle, dir);
  const name = fs.readdirSync(full).find((f) => f.includes(`_${version}_`) && f.endsWith(suffix));
  if (!name) throw new Error(`no ${suffix} for ${version} in ${full}`);
  return path.join(full, name);
}

fs.rmSync(out, { recursive: true, force: true });
fs.mkdirSync(out, { recursive: true });

const platforms = {};
for (const [dir, suffix, keys] of [
  ["nsis", "-setup.exe", ["windows-x86_64", "windows-x86_64-nsis"]],
  ["msi", ".msi", ["windows-x86_64-msi"]],
]) {
  const file = find(dir, suffix);
  const sigFile = `${file}.sig`;
  if (!fs.existsSync(sigFile)) {
    throw new Error(`${path.basename(sigFile)} missing: build with TAURI_SIGNING_PRIVATE_KEY set`);
  }
  const name = assetName(file);
  fs.copyFileSync(file, path.join(out, name));
  const entry = {
    signature: fs.readFileSync(sigFile, "utf8").trim(),
    url: `https://github.com/${REPO}/releases/download/v${version}/${name}`,
  };
  for (const key of keys) platforms[key] = entry;
}

const manifest = {
  version,
  notes: changelog[version].en.map((n) => `- ${n}`).join("\n"),
  pub_date: new Date().toISOString(),
  platforms,
};
fs.writeFileSync(path.join(out, "latest.json"), JSON.stringify(manifest, null, 2) + "\n");

console.log(`v${version}: ${fs.readdirSync(out).join(", ")}`);
console.log(`\ngh release create v${version} target/release/upload/* --title "Claude Usage Widget ${version}" --notes-file <notes.md>`);

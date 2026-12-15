#!/usr/bin/env node
// Used by the GitHub Action before building the Rust launcher: writes the release version into
// launcher-rs/Cargo.toml (the app reads it from CARGO_PKG_VERSION). Betas keep their suffix ("2.0.0-dev" is a
// valid Cargo version), so the Rust launcher knows it is a beta exactly like package.json does for Electron.
// Usage: RELEASE_VERSION=2.0.0-dev node tools/rust-version.js [path/to/Cargo.toml]
const fs = require('fs');
const path = require('path');

const version = (process.env.RELEASE_VERSION || '').trim().replace(/^v/, '');
if (!/^\d+\.\d+\.\d+(-dev)?$/.test(version)) {
  console.error(`::error::RELEASE_VERSION invalide pour Cargo: "${version}"`);
  process.exit(1);
}

const file = path.resolve(process.argv[2] || path.join(__dirname, '..', 'launcher-rs', 'Cargo.toml'));
const text = fs.readFileSync(file, 'utf8');
// Only the version line of the [package] table (dependencies have their own "version = ..." inside braces).
const pkg = /^\[package\][^\[]*?^version\s*=\s*"[^"]*"/m;
if (!pkg.test(text)) {
  console.error(`::error::Pas de version dans [package] de ${file}`);
  process.exit(1);
}
const updated = text.replace(pkg, (block) => block.replace(/^version\s*=\s*"[^"]*"/m, `version = "${version}"`));
fs.writeFileSync(file, updated);
console.log(`${path.relative(process.cwd(), file)}: version ${version}`);

#!/usr/bin/env node
// Lists the DLLs a Windows exe imports (its PE import table), and fails if one of the forbidden ones is there.
// Used by the release workflow: the Rust launcher replaces the Electron exe in place, so it must not need the
// VC++ runtime (vcruntime140.dll, msvcp140.dll, api-ms-win-crt-*), which a clean Windows may not have.
// Usage: node tools/pe-imports.js <file.exe> [--forbid <regex>]
const fs = require('fs');

function peImports(buf) {
  const fail = (why) => {
    throw new Error(`Not a valid PE file: ${why}`);
  };
  if (buf.readUInt16LE(0) !== 0x5a4d) fail('no MZ header');
  const pe = buf.readUInt32LE(0x3c);
  if (buf.readUInt32LE(pe) !== 0x00004550) fail('no PE signature');
  const coff = pe + 4;
  const sections = buf.readUInt16LE(coff + 2);
  const optSize = buf.readUInt16LE(coff + 16);
  const opt = coff + 20;
  const magic = buf.readUInt16LE(opt);
  const dirs = magic === 0x20b ? opt + 112 : magic === 0x10b ? opt + 96 : fail(`unknown optional header ${magic}`);
  const importRva = buf.readUInt32LE(dirs + 8); // data directory 1 = imports
  const table = opt + optSize;
  const toOffset = (rva) => {
    for (let i = 0; i < sections; i++) {
      const s = table + i * 40;
      const va = buf.readUInt32LE(s + 12);
      const size = Math.max(buf.readUInt32LE(s + 8), buf.readUInt32LE(s + 16));
      if (rva >= va && rva < va + size) return rva - va + buf.readUInt32LE(s + 20);
    }
    return fail(`RVA ${rva} outside the sections`);
  };
  const names = [];
  if (!importRva) return names;
  for (let d = toOffset(importRva); ; d += 20) {
    const nameRva = buf.readUInt32LE(d + 12);
    if (!nameRva) break;
    const at = toOffset(nameRva);
    names.push(buf.toString('latin1', at, buf.indexOf(0, at)));
  }
  return names;
}

if (require.main === module) {
  const [file, flag, pattern] = process.argv.slice(2);
  if (!file) {
    console.error('Usage: node tools/pe-imports.js <file.exe> [--forbid <regex>]');
    process.exit(2);
  }
  const imports = peImports(fs.readFileSync(file));
  console.log(imports.join('\n'));
  if (flag === '--forbid') {
    const bad = imports.filter((name) => new RegExp(pattern, 'i').test(name));
    if (bad.length) {
      console.error(`::error::${file} imports ${bad.join(', ')}`);
      process.exit(1);
    }
  }
}

module.exports = { peImports };

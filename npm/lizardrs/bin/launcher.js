"use strict";

const fs = require("node:fs");
const path = require("node:path");
const { spawnSync } = require("node:child_process");

const PLATFORMS = new Set([
  "linux-x64",
  "linux-arm64",
  "darwin-x64",
  "darwin-arm64",
  "win32-x64",
]);

function fail(message) {
  process.stderr.write(`lizardrs: ${message}\n`);
  process.exit(1);
}

function resolveBinary(name) {
  return name === "lizardrs" ? process.env.LIZARDRS_BIN : process.env.LIZARDRS_BENCH_BIN;
}

function platformBinary(name) {
  const platform = `${process.platform}-${process.arch}`;
  if (!PLATFORMS.has(platform)) {
    fail(`unsupported platform ${platform}; use cargo install or a release archive`);
  }
  const packageName = `@lizardrs/${platform}`;
  let packageJson;
  try {
    packageJson = require.resolve(`${packageName}/package.json`);
  } catch {
    fail(`missing optional package ${packageName}; reinstall lizardrs`);
  }
  const extension = process.platform === "win32" ? ".exe" : "";
  const candidate = path.join(path.dirname(packageJson), "bin", `${name}${extension}`);
  if (!fs.existsSync(candidate)) {
    fail(`binary not found: ${candidate}`);
  }
  return candidate;
}

function run(name) {
  const override = resolveBinary(name);
  const binary = override || platformBinary(name);
  const result = spawnSync(binary, process.argv.slice(2), { stdio: "inherit" });
  if (result.error) {
    fail(result.error.message);
  }
  if (result.signal) {
    process.kill(process.pid, result.signal);
    return;
  }
  process.exit(typeof result.status === "number" ? result.status : 1);
}

module.exports = { run };

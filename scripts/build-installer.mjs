import fs from "node:fs";
import path from "node:path";
import { execFileSync, spawnSync } from "node:child_process";
import { createRequire } from "node:module";

const require = createRequire(import.meta.url);
const root = process.cwd();

const versionTsPath = path.join(root, "src", "version.ts");
let appVersion = "0.0.0";
let appChannel = "";

if (fs.existsSync(versionTsPath)) {
  const content = fs.readFileSync(versionTsPath, "utf8");
  const vMatch = content.match(/export\s+const\s+APP_VERSION\s*=\s*"([^"]+)"/);
  const cMatch = content.match(/export\s+const\s+APP_CHANNEL\s*=\s*"([^"]*)"/);
  if (vMatch) appVersion = vMatch[1];
  if (cMatch) appChannel = cMatch[1];
} else {
  const pkg = JSON.parse(fs.readFileSync(path.join(root, "package.json"), "utf8"));
  appVersion = pkg.version || "0.6.2";
}

const versionFull = appChannel ? `${appVersion} ${appChannel}` : appVersion;
const versionTag = appChannel ? `v${appVersion}-${appChannel.toLowerCase()}` : `v${appVersion}`;
const installerFileName = `FractalLauncher-${versionTag}-Setup.exe`;

console.log(`\nВерсия сборки: ${versionFull}`);
console.log(`Файл установщика: ${installerFileName}\n`);

const tauriReleaseDir = path.join(root, "src-tauri", "target", "release");
const tauriExeCandidates = [
  path.join(tauriReleaseDir, "fractal-launcher.exe"),
  path.join(tauriReleaseDir, "FractalLauncher.exe")
];
const tauriExe = tauriExeCandidates.find(p => fs.existsSync(p));

const installerDir = path.join(root, "installer");
const stageDir = path.join(installerDir, ".stage");
const payloadZip = path.join(installerDir, "payload.zip");
const csproj = path.join(installerDir, "FractalInstaller.csproj");
const releaseDir = path.join(root, "release");
const iconPath = path.join(root, "src-tauri", "icons", "icon.ico");

if (!tauriExe) {
  console.error(
    "Не найден релизный бинарник Tauri (src-tauri/target/release/fractal-launcher.exe).\n" +
    "   Сначала выполните: npm run tauri:build -- --no-bundle"
  );
  process.exit(1);
}

if (!fs.existsSync(iconPath)) {
  console.error("Не найдена иконка src-tauri/icons/icon.ico.");
  process.exit(1);
}

const dotnetCheck = spawnSync("dotnet", ["--version"], { encoding: "utf8" });
if (dotnetCheck.status !== 0) {
  console.error(
    "Не найден .NET 8 SDK (команда dotnet). Установите .NET 8 SDK: https://dotnet.microsoft.com/download/dotnet/8.0"
  );
  process.exit(1);
}
const dotnetMajor = parseInt((dotnetCheck.stdout || "").trim().split(".")[0], 10);
if (Number.isFinite(dotnetMajor) && dotnetMajor < 8) {
  console.error(`Нужен .NET 8 SDK или новее (найдена версия ${dotnetCheck.stdout.trim()}).`);
  process.exit(1);
}

const psQuote = s => `'${s.replace(/'/g, "''")}'`;

try {
  console.log("[1/3] Готовим файлы Tauri и упаковываем payload.zip...");
  fs.rmSync(stageDir, { recursive: true, force: true });
  fs.mkdirSync(stageDir, { recursive: true });
  if (fs.existsSync(payloadZip)) fs.unlinkSync(payloadZip);

  fs.copyFileSync(tauriExe, path.join(stageDir, "FractalLauncher.exe"));

  for (const entry of fs.readdirSync(tauriReleaseDir, { withFileTypes: true })) {
    if (entry.isFile() && entry.name.toLowerCase().endsWith(".dll")) {
      fs.copyFileSync(path.join(tauriReleaseDir, entry.name), path.join(stageDir, entry.name));
    }
  }

  const resourcesDir = path.join(tauriReleaseDir, "resources");
  if (fs.existsSync(resourcesDir) && fs.statSync(resourcesDir).isDirectory()) {
    fs.cpSync(resourcesDir, path.join(stageDir, "resources"), { recursive: true });
  }

  let zipped = false;
  try {
    const sevenBin = require("7zip-bin");
    if (sevenBin?.path7za && fs.existsSync(sevenBin.path7za)) {
      execFileSync(
        sevenBin.path7za,
        ["a", "-tzip", "-mx=9", payloadZip, "*"],
        { cwd: stageDir, stdio: "inherit" }
      );
      zipped = true;
    }
  } catch {}

  if (!zipped) {
    execFileSync(
      "powershell",
      [
        "-NoProfile",
        "-Command",
        `Compress-Archive -Path ${psQuote(path.join(stageDir, "*"))} -DestinationPath ${psQuote(payloadZip)} -CompressionLevel Optimal -Force`
      ],
      { stdio: "inherit" }
    );
  }

  console.log(`[2/3] Собираем единый ${installerFileName} (.NET 8 + WebView2)...`);
  
  execFileSync(
    "dotnet",
    ["publish", csproj, "-c", "Release", `-p:AppVersion=${appVersion}`],
    { stdio: "inherit" }
  );

  const builtExe = path.join(
    installerDir,
    "bin",
    "Release",
    "net8.0-windows",
    "win-x64",
    "publish",
    "FractalLauncher-Setup.exe"
  );
  if (!fs.existsSync(builtExe)) {
    throw new Error(`Собранный файл не найден: ${builtExe}`);
  }

  fs.mkdirSync(releaseDir, { recursive: true });
  const finalExe = path.join(releaseDir, installerFileName);
  fs.copyFileSync(builtExe, finalExe);

  const sizeMb = (fs.statSync(finalExe).size / (1024 * 1024)).toFixed(1);
  console.log(`\n[3/3] Готово! Установщик: ${finalExe} (${sizeMb} MB)\n`);
} finally {
  fs.rmSync(stageDir, { recursive: true, force: true });
  if (fs.existsSync(payloadZip)) {
    try { fs.unlinkSync(payloadZip); } catch {}
  }
}
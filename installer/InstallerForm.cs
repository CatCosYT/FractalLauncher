using System.Diagnostics;
using System.IO.Compression;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Text.Json;
using Microsoft.Web.WebView2.Core;
using Microsoft.Web.WebView2.WinForms;
using Microsoft.Win32;

namespace FractalInstaller;

public sealed class InstallerForm : Form
{
    private const int WM_NCLBUTTONDOWN = 0xA1;
    private const int HTCAPTION = 0x2;

    private const string UninstallRegPath =
        @"Software\Microsoft\Windows\CurrentVersion\Uninstall\FractalLauncher";

    private static readonly string DefaultDataDir = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData),
        "fractal-launcher",
        "FractalLauncher"
    );

    private static readonly string WebViewDataRoot =
        Path.Combine(Path.GetTempPath(), "FractalLauncherSetupWebView2");

    private static readonly string[] LegacyElectronEntries =
    [
        "locales",
        "resources",
        "swiftshader",
        "chrome_100_percent.pak",
        "chrome_200_percent.pak",
        "d3dcompiler_47.dll",
        "ffmpeg.dll",
        "icudtl.dat",
        "libEGL.dll",
        "libGLESv2.dll",
        "LICENSE.electron.txt",
        "LICENSES.chromium.html",
        "resources.pak",
        "snapshot_blob.bin",
        "v8_context_snapshot.bin",
        "vk_swiftshader.dll",
        "vk_swiftshader_icd.json",
        "vulkan-1.dll"
    ];

    [DllImport("user32.dll")]
    private static extern bool ReleaseCapture();

    [DllImport("user32.dll")]
    private static extern IntPtr SendMessage(IntPtr hWnd, int msg, int wParam, int lParam);

    [DllImport("user32.dll")]
    private static extern int SetWindowRgn(IntPtr hWnd, IntPtr hRgn, bool bRedraw);

    [DllImport("gdi32.dll")]
    private static extern IntPtr CreateRoundRectRgn(
        int left,
        int top,
        int right,
        int bottom,
        int widthEllipse,
        int heightEllipse
    );

    [DllImport("gdi32.dll")]
    private static extern bool DeleteObject(IntPtr hObject);

    private readonly bool _isUninstall;
    private readonly bool _autoUpdate;
    private readonly string _installDirDefault;
    private readonly string _appVersion;

    private string _uninstallTargetDir;
    private WebView2? _webView;
    private string? _webViewUserDataDir;
    private volatile bool _busy;

    private static readonly JsonSerializerOptions JsonOpts = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase
    };

    private static readonly Lazy<long> RequiredMbCache = new(() =>
    {
        try
        {
            using var s = Assembly.GetExecutingAssembly().GetManifestResourceStream("payload.zip");
            if (s != null)
            {
                using var archive = new ZipArchive(s, ZipArchiveMode.Read);
                var mb = Math.Max(20, archive.Entries.Sum(e => e.Length) / (1024 * 1024) + 15);
                Log.Info($"Требуется места (по payload): {mb} MB");
                return mb;
            }
        }
        catch (Exception ex)
        {
            Log.Error("Не удалось оценить размер payload", ex);
        }

        return 40;
    });

    public InstallerForm(bool isUninstall, string? targetDir, bool autoUpdate = false)
    {
        _isUninstall = isUninstall;
        _autoUpdate = autoUpdate && !isUninstall;

        _installDirDefault = Path.Combine(
            Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
            "FractalLauncher"
        );

        _uninstallTargetDir = !string.IsNullOrWhiteSpace(targetDir)
            ? targetDir
            : ReadInstallLocationFromRegistry() ?? _installDirDefault;

        var infoVer = Assembly.GetExecutingAssembly()
            .GetCustomAttribute<AssemblyInformationalVersionAttribute>()?.InformationalVersion;

        _appVersion = string.IsNullOrWhiteSpace(infoVer)
            ? "0.6.1"
            : infoVer.Split('+')[0];

        Log.Info($"InstallerForm: mode={(isUninstall ? "uninstall" : "install")}, version={_appVersion}, uninstallTarget={_uninstallTargetDir}");

        Text = L10n.T(_isUninstall
            ? "window.uninstall"
            : _autoUpdate
                ? "window.update"
                : "window.install");

        FormBorderStyle = FormBorderStyle.None;
        StartPosition = FormStartPosition.CenterScreen;
        Size = new Size(560, 420);
        BackColor = Color.FromArgb(8, 10, 19);

        try
        {
            if (!string.IsNullOrEmpty(Environment.ProcessPath))
                Icon = Icon.ExtractAssociatedIcon(Environment.ProcessPath);
        }
        catch
        {
        }

        Shown += async (_, _) => await InitWebViewAsync();

        FormClosed += (_, _) =>
        {
            CleanupTempSelfIfNeeded();
            CleanupWebViewUserData();
        };
    }

    protected override void OnHandleCreated(EventArgs e)
    {
        base.OnHandleCreated(e);
        ApplyWindowRounding();
    }

    protected override void OnSizeChanged(EventArgs e)
    {
        base.OnSizeChanged(e);
        ApplyWindowRounding();
    }

    private void ApplyWindowRounding()
    {
        if (!IsHandleCreated || Width <= 0 || Height <= 0)
            return;

        var scale = DeviceDpi / 96.0;
        var diameter = Math.Max(20, (int)Math.Round(32 * scale));

        ApplyRoundRgn(Handle, Width, Height, diameter);

        if (_webView != null && _webView.IsHandleCreated)
        {
            ApplyRoundRgn(_webView.Handle, _webView.Width, _webView.Height, diameter);
        }
    }

    private static void ApplyRoundRgn(IntPtr hwnd, int w, int h, int diameter)
    {
        if (hwnd == IntPtr.Zero || w <= 0 || h <= 0)
            return;

        var rgn = CreateRoundRectRgn(0, 0, w + 1, h + 1, diameter, diameter);

        if (rgn != IntPtr.Zero && SetWindowRgn(hwnd, rgn, true) == 0)
        {
            DeleteObject(rgn);
        }
    }

    private async Task InitWebViewAsync()
    {
        Log.Info("WebView2: инициализация началась");

        var loading = new Label
        {
            Text = "Загрузка…",
            Dock = DockStyle.Fill,
            TextAlign = ContentAlignment.MiddleCenter,
            ForeColor = Color.FromArgb(140, 150, 175),
            BackColor = Color.FromArgb(8, 10, 19),
            Font = new Font("Segoe UI", 10f)
        };

        Controls.Add(loading);

        try
        {
            CleanupStaleWebViewDirs();

            _webViewUserDataDir = Path.Combine(WebViewDataRoot, Environment.ProcessId.ToString());

            CoreWebView2Environment env;

            using (Log.Stage("WebView2: CoreWebView2Environment.CreateAsync"))
                env = await CoreWebView2Environment.CreateAsync(null, _webViewUserDataDir);

            _webView = new WebView2
            {
                Dock = DockStyle.Fill,
                DefaultBackgroundColor = Color.FromArgb(8, 10, 19)
            };

            _webView.SizeChanged += (_, _) => ApplyWindowRounding();
            Controls.Add(_webView);

            using (Log.Stage("WebView2: EnsureCoreWebView2Async"))
                await _webView.EnsureCoreWebView2Async(env);

            Controls.Remove(loading);
            loading.Dispose();

            _webView.CoreWebView2.Settings.AreDefaultContextMenusEnabled = false;
            _webView.CoreWebView2.Settings.AreDevToolsEnabled = false;
            _webView.CoreWebView2.Settings.IsStatusBarEnabled = false;

            _webView.CoreWebView2.WebMessageReceived += OnWebMessageReceived;

            var html = L10n.FillHtml(ReadEmbeddedText("ui.index.html"));

            _webView.CoreWebView2.NavigationCompleted += (_, _) =>
            {
                Log.Info("WebView2: навигация завершена, UI готов");
                SendInitState();
            };

            _webView.NavigateToString(html);

            ApplyWindowRounding();
        }
        catch (Exception ex)
        {
            Log.Error("Не удалось инициализировать WebView2", ex);

            MessageBox.Show(
                L10n.F("webview.fail", ("msg", ex.Message)),
                "FractalLauncher",
                MessageBoxButtons.OK,
                MessageBoxIcon.Error
            );

            Close();
        }
    }

    private static void CleanupStaleWebViewDirs()
    {
        try
        {
            if (!Directory.Exists(WebViewDataRoot))
                return;

            foreach (var dir in Directory.GetDirectories(WebViewDataRoot))
            {
                var name = Path.GetFileName(dir);

                if (!int.TryParse(name, out var pid) || pid == Environment.ProcessId)
                    continue;

                bool alive;

                try
                {
                    using var _ = Process.GetProcessById(pid);
                    alive = true;
                }
                catch (ArgumentException)
                {
                    alive = false;
                }

                if (!alive)
                {
                    try
                    {
                        Directory.Delete(dir, true);
                        Log.Info($"Удалена старая папка WebView2 (PID {pid})");
                    }
                    catch
                    {
                    }
                }
            }
        }
        catch
        {
        }
    }

    private void CleanupWebViewUserData()
    {
        try
        {
            _webView?.Dispose();

            if (_webViewUserDataDir != null && Directory.Exists(_webViewUserDataDir))
                Directory.Delete(_webViewUserDataDir, true);
        }
        catch (Exception ex)
        {
            Log.Info($"Папка WebView2 не удалена сразу (не критично): {ex.Message}");
        }
    }

    private static (bool desktop, bool startMenu) ReadShortcutPrefs(string installDir)
    {
        try
        {
            var metaPath = Path.Combine(installDir, ".install-meta.json");

            if (File.Exists(metaPath))
            {
                using var doc = JsonDocument.Parse(File.ReadAllText(metaPath));

                static bool Has(JsonElement root, string name) =>
                    root.TryGetProperty(name, out var v) &&
                    v.ValueKind == JsonValueKind.String &&
                    !string.IsNullOrWhiteSpace(v.GetString());

                return (
                    Has(doc.RootElement, "desktopLnk"),
                    Has(doc.RootElement, "startMenuLnk")
                );
            }
        }
        catch
        {
        }

        return (true, true);
    }

    private void SendInitState()
    {
        var regDir = ReadInstallLocationFromRegistry();
        var regVer = ReadDisplayVersionFromRegistry();

        var candidateDir = !string.IsNullOrWhiteSpace(regDir)
            ? regDir
            : _installDirDefault;

        var isInstalled = File.Exists(Path.Combine(candidateDir, "FractalLauncher.exe"));

        if (isInstalled && !_isUninstall && !_autoUpdate)
        {
            _uninstallTargetDir = candidateDir;
        }

        string pathToCheck;

        if (_autoUpdate)
        {
            if (string.IsNullOrWhiteSpace(_uninstallTargetDir) || !Directory.Exists(_uninstallTargetDir))
            {
                _uninstallTargetDir = isInstalled ? candidateDir : _installDirDefault;
            }

            pathToCheck = _uninstallTargetDir;
            isInstalled = File.Exists(Path.Combine(pathToCheck, "FractalLauncher.exe"));
        }
        else
        {
            pathToCheck = _isUninstall
                ? _uninstallTargetDir
                : isInstalled
                    ? candidateDir
                    : _installDirDefault;
        }

        var (requiredMb, freeMb) = GetDiskStats(pathToCheck);
        var (desktopShortcut, startMenuShortcut) = ReadShortcutPrefs(pathToCheck);

        Log.Info($"Init state: autoUpdate={_autoUpdate}, installed={isInstalled}, dir={pathToCheck}, required={requiredMb} MB, free={freeMb} MB");

        SendToUi(new
        {
            type = "init",
            mode = _isUninstall ? "uninstall" : _autoUpdate ? "update" : "install",
            autoUpdate = _autoUpdate,
            version = _appVersion,
            isInstalled,
            installedVersion = isInstalled ? (regVer ?? _appVersion) : null,
            installDir = pathToCheck,
            dataDir = DefaultDataDir,
            requiredMb,
            freeMb,
            desktopShortcut,
            lang = L10n.Lang,
            startMenuShortcut,
            l10n = L10n.GetTable()
        });
    }

    private void OnWebMessageReceived(object? sender, CoreWebView2WebMessageReceivedEventArgs e)
    {
        try
        {
            using var doc = JsonDocument.Parse(e.WebMessageAsJson);
            var root = doc.RootElement;

            var type = root.GetProperty("type").GetString();
            Log.Info($"UI message: {type}");

            switch (type)
            {
                case "drag":
                    if (MouseButtons == MouseButtons.Left)
                    {
                        ReleaseCapture();
                        SendMessage(Handle, WM_NCLBUTTONDOWN, HTCAPTION, 0);
                    }
                    break;

                case "minimize":
                    WindowState = FormWindowState.Minimized;
                    break;

                case "close":
                    if (!_busy)
                        Close();
                    break;

                case "browse":
                {
                    var current = root.TryGetProperty("current", out var c)
                        ? c.GetString()
                        : _installDirDefault;

                    using var dlg = new FolderBrowserDialog
                    {
                        Description = L10n.T("browse.title"),
                        UseDescriptionForTitle = true,
                        ShowNewFolderButton = true,
                        SelectedPath = !string.IsNullOrWhiteSpace(current) && Directory.Exists(current)
                            ? current
                            : _installDirDefault
                    };

                    if (dlg.ShowDialog(this) == DialogResult.OK && !string.IsNullOrWhiteSpace(dlg.SelectedPath))
                    {
                        var chosen = dlg.SelectedPath;

                        if (!chosen.EndsWith("FractalLauncher", StringComparison.OrdinalIgnoreCase))
                        {
                            chosen = Path.Combine(chosen, "FractalLauncher");
                        }

                        var (requiredMb, freeMb) = GetDiskStats(chosen);

                        Log.Info($"Папка выбрана: {chosen}");

                        SendToUi(new
                        {
                            type = "dirPicked",
                            installDir = chosen,
                            requiredMb,
                            freeMb
                        });
                    }

                    break;
                }

                case "checkDir":
                {
                    var dir = root.TryGetProperty("installDir", out var d)
                        ? d.GetString() ?? _installDirDefault
                        : _installDirDefault;

                    var (requiredMb, freeMb) = GetDiskStats(dir);

                    SendToUi(new
                    {
                        type = "diskInfo",
                        requiredMb,
                        freeMb
                    });

                    break;
                }

                case "startInstall":
                {
                    if (_busy)
                        return;

                    var installDir = root.GetProperty("installDir").GetString() ?? _installDirDefault;

                    var desktopShortcut =
                        !root.TryGetProperty("desktopShortcut", out var ds) || ds.GetBoolean();

                    var startMenuShortcut =
                        !root.TryGetProperty("startMenuShortcut", out var sm) || sm.GetBoolean();

                    var isRepair =
                        root.TryGetProperty("isRepair", out var rp) && rp.GetBoolean();

                    var isUpdate =
                        root.TryGetProperty("isUpdate", out var up) && up.GetBoolean();

                    _ = Task.Run(() => RunInstallAsync(
                        installDir,
                        desktopShortcut,
                        startMenuShortcut,
                        isRepair,
                        isUpdate
                    ));

                    break;
                }

                case "launch":
                {
                    var installDir = root.TryGetProperty("installDir", out var d)
                        ? d.GetString()
                        : _installDirDefault;

                    var resolvedDir = string.IsNullOrWhiteSpace(installDir)
                        ? _installDirDefault
                        : installDir;

                    var exe = Path.Combine(resolvedDir, "FractalLauncher.exe");

                    Log.Info($"Запуск лаунчера: {exe}");

                    if (File.Exists(exe))
                    {
                        Process.Start(new ProcessStartInfo
                        {
                            FileName = exe,
                            WorkingDirectory = resolvedDir,
                            UseShellExecute = true
                        });
                    }

                    Close();
                    break;
                }

                case "startUninstall":
                {
                    if (_busy)
                        return;

                    var removeUserData =
                        root.TryGetProperty("removeUserData", out var rd) && rd.GetBoolean();

                    _ = Task.Run(() => RunUninstallAsync(removeUserData));

                    break;
                }
            }
        }
        catch (Exception ex)
        {
            Log.Error("Ошибка обработки сообщения UI", ex);
            SendToUi(new { type = "error", message = ex.Message });
        }
    }

    private async Task RunInstallAsync(
        string installDir,
        bool desktopShortcut,
        bool startMenuShortcut,
        bool isRepair,
        bool isUpdate = false)
    {
        _busy = true;
        var totalSw = Stopwatch.StartNew();

        try
        {
            installDir = Path.GetFullPath(installDir.Trim());

            Log.Info($"Установка: dir={installDir}, desktop={desktopShortcut}, startMenu={startMenuShortcut}, repair={isRepair}, update={isUpdate}");

            SendToUi(new
            {
                type = "progress",
                percent = 2,
                message = L10n.T("be.prepare")
            });

            KillRunningLauncher();

            if (isUpdate || isRepair)
            {
                CleanupLegacyElectronFiles(installDir);
            }

            SendToUi(new
            {
                type = "progress",
                percent = 4,
                message = L10n.T("be.readArchive")
            });

            using var payloadStream = Assembly.GetExecutingAssembly().GetManifestResourceStream("payload.zip")
                ?? throw new InvalidOperationException(L10n.T("be.noPayload"));

            Log.Info($"payload.zip открыт: {payloadStream.Length / (1024 * 1024)} MB");

            Directory.CreateDirectory(installDir);

            using var archive = new ZipArchive(payloadStream, ZipArchiveMode.Read);

            var fileEntries = archive.Entries
                .Where(e => !string.IsNullOrEmpty(e.Name))
                .ToList();

            var totalCount = Math.Max(1, fileEntries.Count);
            var totalBytes = Math.Max(1L, fileEntries.Sum(e => Math.Max(1L, e.Length)));

            Log.Info($"Архив: {totalCount} файлов, {totalBytes / (1024 * 1024)} MB в распакованном виде");

            long copiedBytes = 0;
            int doneCount = 0;
            long lastEmitMs = 0;

            var sw = Stopwatch.StartNew();

            var fullBase = installDir.TrimEnd(Path.DirectorySeparatorChar) + Path.DirectorySeparatorChar;

            var actionWord = isUpdate
                ? L10n.T("be.wordUpdate")
                : isRepair
                    ? L10n.T("be.wordRepair")
                    : L10n.T("be.wordExtract");

            SendToUi(new
            {
                type = "progress",
                percent = 6,
                message = $"{actionWord}..."
            });

            foreach (var entry in archive.Entries)
            {
                var rel = entry.FullName.Replace('/', Path.DirectorySeparatorChar);
                var destPath = Path.GetFullPath(Path.Combine(installDir, rel));

                if (!destPath.StartsWith(fullBase, StringComparison.OrdinalIgnoreCase))
                    throw new InvalidOperationException(L10n.F("be.unsafePath", ("path", entry.FullName)));

                if (string.IsNullOrEmpty(entry.Name))
                {
                    Directory.CreateDirectory(destPath);
                    continue;
                }

                Directory.CreateDirectory(Path.GetDirectoryName(destPath)!);

                using (var src = entry.Open())
                using (var dst = new FileStream(
                           destPath,
                           FileMode.Create,
                           FileAccess.Write,
                           FileShare.None,
                           1 << 20,
                           FileOptions.SequentialScan))
                {
                    src.CopyTo(dst, 1 << 20);
                }

                doneCount++;
                copiedBytes += Math.Max(1L, entry.Length);

                if (doneCount == 1 || doneCount == totalCount || sw.ElapsedMilliseconds - lastEmitMs > 35)
                {
                    lastEmitMs = sw.ElapsedMilliseconds;

                    var pct = Math.Min(92, 6 + (int)Math.Round((copiedBytes * 86.0) / totalBytes));

                    SendToUi(new
                    {
                        type = "progress",
                        percent = pct,
                        message = L10n.F(
                            "be.progress",
                            ("word", actionWord),
                            ("done", doneCount.ToString()),
                            ("total", totalCount.ToString())
                        )
                    });
                }
            }

            var speed = totalBytes / (1024.0 * 1024.0) / Math.Max(0.001, sw.ElapsedMilliseconds / 1000.0);
            Log.Info($"Распаковка завершена: {sw.ElapsedMilliseconds} ms, {doneCount} файлов, {speed:F1} MB/s");

            SendToUi(new
            {
                type = "progress",
                percent = 95,
                message = L10n.T("be.shortcuts")
            });

            var mainExe = Path.Combine(installDir, "FractalLauncher.exe");
            var uninstallExe = Path.Combine(installDir, "Uninstall.exe");
            var selfExe = Environment.ProcessPath;

            if (!string.IsNullOrEmpty(selfExe) && File.Exists(selfExe) &&
                !string.Equals(Path.GetFullPath(selfExe), Path.GetFullPath(uninstallExe), StringComparison.OrdinalIgnoreCase))
            {
                using (Log.Stage("Копирование Uninstall.exe"))
                    File.Copy(selfExe, uninstallExe, overwrite: true);
            }

            string? desktopLnk = null;
            string? startMenuLnk = null;

            if (desktopShortcut && File.Exists(mainExe))
            {
                desktopLnk = Path.Combine(
                    Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory),
                    "FractalLauncher.lnk"
                );

                CreateShortcut(desktopLnk, mainExe, installDir, mainExe, "FractalLauncher");
            }

            if (startMenuShortcut && File.Exists(mainExe))
            {
                var programsDir = Environment.GetFolderPath(Environment.SpecialFolder.Programs);

                startMenuLnk = Path.Combine(programsDir, "FractalLauncher.lnk");

                CreateShortcut(startMenuLnk, mainExe, installDir, mainExe, "FractalLauncher");
            }

            var metaPath = Path.Combine(installDir, ".install-meta.json");

            File.WriteAllText(metaPath, JsonSerializer.Serialize(new
            {
                installDir,
                desktopLnk,
                startMenuLnk
            }, JsonOpts));

            SendToUi(new
            {
                type = "progress",
                percent = 98,
                message = L10n.T("be.finalize")
            });

            RegisterUninstaller(installDir, mainExe, uninstallExe, totalBytes);

            await Task.Delay(180);

            var doneAction = isUpdate ? "update" : isRepair ? "repair" : "install";

            var doneMessage = isUpdate
                ? L10n.F("be.doneUpdate", ("ver", _appVersion))
                : isRepair
                    ? L10n.T("be.doneRepair")
                    : L10n.T("be.doneInstall");

            Log.Info($"Установка завершена за {totalSw.ElapsedMilliseconds} ms ({doneAction})");

            SendToUi(new
            {
                type = "done",
                action = doneAction,
                installDir,
                message = doneMessage
            });
        }
        catch (Exception ex)
        {
            Log.Error("Ошибка установки", ex);
            SendToUi(new { type = "error", message = ex.Message });
        }
        finally
        {
            _busy = false;
        }
    }

    private static void CleanupLegacyElectronFiles(string installDir)
    {
        if (!Directory.Exists(installDir))
            return;

        var removed = 0;

        foreach (var rel in LegacyElectronEntries)
        {
            var full = Path.Combine(installDir, rel);

            try
            {
                if (Directory.Exists(full))
                {
                    Directory.Delete(full, recursive: true);
                    removed++;
                }
                else if (File.Exists(full))
                {
                    File.Delete(full);
                    removed++;
                }
            }
            catch (Exception ex)
            {
                Log.Info($"Не удалось удалить старый файл Electron ({rel}): {ex.Message}");
            }
        }

        if (removed > 0)
        {
            Log.Info($"Удалено устаревших файлов/папок Electron: {removed}");
        }
    }

    private async Task RunUninstallAsync(bool removeUserData)
    {
        _busy = true;
        var totalSw = Stopwatch.StartNew();

        try
        {
            Log.Info($"Удаление: target={_uninstallTargetDir}, removeUserData={removeUserData}");

            SendToUi(new
            {
                type = "progress",
                percent = 15,
                message = L10n.T("be.uninstClose")
            });

            KillRunningLauncher();

            await Task.Delay(250);

            SendToUi(new
            {
                type = "progress",
                percent = 45,
                message = L10n.T("be.uninstShortcuts")
            });

            var metaPath = Path.Combine(_uninstallTargetDir, ".install-meta.json");

            if (File.Exists(metaPath))
            {
                try
                {
                    using var doc = JsonDocument.Parse(File.ReadAllText(metaPath));

                    if (doc.RootElement.TryGetProperty("desktopLnk", out var d) &&
                        d.ValueKind == JsonValueKind.String)
                    {
                        var p = d.GetString();

                        if (!string.IsNullOrEmpty(p) && File.Exists(p))
                            File.Delete(p);
                    }

                    if (doc.RootElement.TryGetProperty("startMenuLnk", out var s) &&
                        s.ValueKind == JsonValueKind.String)
                    {
                        var p = s.GetString();

                        if (!string.IsNullOrEmpty(p) && File.Exists(p))
                            File.Delete(p);
                    }
                }
                catch (Exception ex)
                {
                    Log.Error("Не удалось прочитать .install-meta.json", ex);
                }
            }
            else
            {
                var defDesk = Path.Combine(
                    Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory),
                    "FractalLauncher.lnk"
                );

                var defMenu = Path.Combine(
                    Environment.GetFolderPath(Environment.SpecialFolder.Programs),
                    "FractalLauncher.lnk"
                );

                if (File.Exists(defDesk))
                    File.Delete(defDesk);

                if (File.Exists(defMenu))
                    File.Delete(defMenu);
            }

            try
            {
                Registry.CurrentUser.DeleteSubKeyTree(UninstallRegPath, false);
            }
            catch
            {
            }

            SendToUi(new
            {
                type = "progress",
                percent = 70,
                message = L10n.T("be.uninstFiles")
            });

            if (IsSafeUninstallDir(_uninstallTargetDir) && Directory.Exists(_uninstallTargetDir))
            {
                using (Log.Stage("Удаление папки установки"))
                    Directory.Delete(_uninstallTargetDir, recursive: true);
            }

            if (removeUserData)
            {
                SendToUi(new
                {
                    type = "progress",
                    percent = 90,
                    message = L10n.T("be.uninstData")
                });

                if (Directory.Exists(DefaultDataDir))
                {
                    using (Log.Stage("Удаление пользовательских данных"))
                        Directory.Delete(DefaultDataDir, recursive: true);
                }
            }

            await Task.Delay(180);

            Log.Info($"Удаление завершено за {totalSw.ElapsedMilliseconds} ms");

            SendToUi(new
            {
                type = "done",
                action = "uninstall",
                message = L10n.T("be.uninstDone")
            });
        }
        catch (Exception ex)
        {
            Log.Error("Ошибка удаления", ex);
            SendToUi(new { type = "error", message = ex.Message });
        }
        finally
        {
            _busy = false;
        }
    }

    private static bool IsSafeUninstallDir(string dir)
    {
        if (string.IsNullOrWhiteSpace(dir))
            return false;

        var full = Path.GetFullPath(dir).TrimEnd(Path.DirectorySeparatorChar);
        var root = Path.GetPathRoot(full)?.TrimEnd(Path.DirectorySeparatorChar);

        if (string.IsNullOrEmpty(root) || string.Equals(full, root, StringComparison.OrdinalIgnoreCase))
            return false;

        var userProfile = Environment
            .GetFolderPath(Environment.SpecialFolder.UserProfile)
            .TrimEnd(Path.DirectorySeparatorChar);

        if (string.Equals(full, userProfile, StringComparison.OrdinalIgnoreCase))
            return false;

        return true;
    }

    private void RegisterUninstaller(
        string installDir,
        string mainExe,
        string uninstallExe,
        long totalBytes)
    {
        using var key = Registry.CurrentUser.CreateSubKey(UninstallRegPath);

        key.SetValue("DisplayName", "Fractal Launcher", RegistryValueKind.String);
        key.SetValue("DisplayVersion", _appVersion, RegistryValueKind.String);
        key.SetValue("Publisher", "Fractal Interactive", RegistryValueKind.String);
        key.SetValue("InstallLocation", installDir, RegistryValueKind.String);
        key.SetValue("DisplayIcon", mainExe, RegistryValueKind.String);
        key.SetValue("UninstallString", $"\"{uninstallExe}\" --uninstall", RegistryValueKind.String);
        key.SetValue("QuietUninstallString", $"\"{uninstallExe}\" --uninstall --silent", RegistryValueKind.String);
        key.SetValue("EstimatedSize", (int)Math.Max(1024, totalBytes / 1024), RegistryValueKind.DWord);
        key.SetValue("NoModify", 1, RegistryValueKind.DWord);
        key.SetValue("NoRepair", 1, RegistryValueKind.DWord);

        Log.Info("Uninstaller зарегистрирован в реестре (HKCU)");
    }

    private static string? ReadInstallLocationFromRegistry()
    {
        try
        {
            using var key = Registry.CurrentUser.OpenSubKey(UninstallRegPath);
            return key?.GetValue("InstallLocation") as string;
        }
        catch
        {
            return null;
        }
    }

    private static string? ReadDisplayVersionFromRegistry()
    {
        try
        {
            using var key = Registry.CurrentUser.OpenSubKey(UninstallRegPath);
            return key?.GetValue("DisplayVersion") as string;
        }
        catch
        {
            return null;
        }
    }

    private static void KillRunningLauncher()
    {
        var procs = Process.GetProcessesByName("FractalLauncher")
            .Concat(Process.GetProcessesByName("fractal-launcher"))
            .ToArray();

        if (procs.Length == 0)
        {
            Log.Info("KillRunningLauncher: запущенных процессов нет");
            return;
        }

        Log.Info($"KillRunningLauncher: найдено процессов — {procs.Length}");

        foreach (var p in procs)
        {
            try
            {
                p.Kill();
            }
            catch (Exception ex)
            {
                Log.Info($"Kill не удался: {ex.Message}");
            }
        }

        var sw = Stopwatch.StartNew();

        foreach (var p in procs)
        {
            try
            {
                var left = 3000 - (int)sw.ElapsedMilliseconds;

                if (left > 0)
                    p.WaitForExit(left);
            }
            catch
            {
            }
            finally
            {
                p.Dispose();
            }
        }

        Log.Info($"KillRunningLauncher: ожидание завершения — {sw.ElapsedMilliseconds} ms");
    }

    private static void CreateShortcut(
        string shortcutPath,
        string targetPath,
        string workingDir,
        string iconPath,
        string description)
    {
        Directory.CreateDirectory(Path.GetDirectoryName(shortcutPath)!);

        var shellType = Type.GetTypeFromProgID("WScript.Shell")
            ?? throw new InvalidOperationException("WScript.Shell недоступен");

        object? shell = null;
        object? shortcut = null;

        try
        {
            shell = Activator.CreateInstance(shellType)!;

            shortcut = shellType.InvokeMember(
                "CreateShortcut",
                BindingFlags.InvokeMethod,
                null,
                shell,
                new object[] { shortcutPath }
            )!;

            var st = shortcut.GetType();

            st.InvokeMember("TargetPath", BindingFlags.SetProperty, null, shortcut, new object[] { targetPath });
            st.InvokeMember("WorkingDirectory", BindingFlags.SetProperty, null, shortcut, new object[] { workingDir });
            st.InvokeMember("IconLocation", BindingFlags.SetProperty, null, shortcut, new object[] { iconPath });
            st.InvokeMember("Description", BindingFlags.SetProperty, null, shortcut, new object[] { description });
            st.InvokeMember("Save", BindingFlags.InvokeMethod, null, shortcut, null);

            Log.Info($"Ярлык создан: {shortcutPath}");
        }
        finally
        {
            if (shortcut != null)
            {
                try
                {
                    Marshal.FinalReleaseComObject(shortcut);
                }
                catch
                {
                }
            }

            if (shell != null)
            {
                try
                {
                    Marshal.FinalReleaseComObject(shell);
                }
                catch
                {
                }
            }
        }
    }

    private static (long requiredMb, long freeMb) GetDiskStats(string targetPath)
    {
        long freeMb = 0;

        try
        {
            var root = Path.GetPathRoot(Path.GetFullPath(targetPath)) ?? "C:\\";
            var drive = new DriveInfo(root);
            freeMb = drive.AvailableFreeSpace / (1024 * 1024);
        }
        catch
        {
        }

        return (RequiredMbCache.Value, freeMb);
    }

    private static string ReadEmbeddedText(string name)
    {
        using var stream = Assembly.GetExecutingAssembly().GetManifestResourceStream(name)
            ?? throw new FileNotFoundException($"Не найден встроенный ресурс: {name}");

        using var reader = new StreamReader(stream);
        return reader.ReadToEnd();
    }

    private void SendToUi(object payload)
    {
        if (IsDisposed || !IsHandleCreated)
            return;

        string json;

        try
        {
            json = JsonSerializer.Serialize(payload, JsonOpts);
        }
        catch (Exception ex)
        {
            Log.Error("SendToUi: ошибка сериализации", ex);
            return;
        }

        void Post()
        {
            try
            {
                if (IsDisposed)
                    return;

                _webView?.CoreWebView2?.PostWebMessageAsJson(json);
            }
            catch (Exception ex)
            {
                Log.Error("SendToUi: ошибка отправки в UI", ex);
            }
        }

        try
        {
            if (InvokeRequired)
                BeginInvoke((Action)Post);
            else
                Post();
        }
        catch (ObjectDisposedException)
        {
        }
        catch (InvalidOperationException)
        {
        }
    }

    private void CleanupTempSelfIfNeeded()
    {
        if (!_isUninstall && !_autoUpdate)
            return;

        var selfPath = Environment.ProcessPath;

        if (string.IsNullOrEmpty(selfPath))
            return;

        if (Path.GetDirectoryName(selfPath)?.TrimEnd('\\')
                .Equals(Path.GetTempPath().TrimEnd('\\'), StringComparison.OrdinalIgnoreCase) == true)
        {
            try
            {
                Log.Info($"Запланировано удаление временной копии: {selfPath}");

                Process.Start(new ProcessStartInfo
                {
                    FileName = "cmd.exe",
                    Arguments = $"/c ping 127.0.0.1 -n 3 > nul & del /f /q \"{selfPath}\"",
                    CreateNoWindow = true,
                    UseShellExecute = false
                });
            }
            catch
            {
            }
        }
    }
}
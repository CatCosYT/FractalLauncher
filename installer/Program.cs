using System.Diagnostics;

namespace FractalInstaller;

internal static class Program
{
    [STAThread]
    static void Main(string[] args)
    {
        Log.Init();
        Log.Info("==================================================");
        Log.Info($"FractalLauncher Setup. PID={Environment.ProcessId}");
        Log.Info($"Args: [{string.Join(", ", args)}]");
        Log.Info($"OS={Environment.OSVersion}; CPUs={Environment.ProcessorCount}; 64bitOS={Environment.Is64BitOperatingSystem}");
        Log.Info($"Exe={Environment.ProcessPath}");
        Log.Info($"TEMP={Path.GetTempPath()}");
        Log.Info($"Log={Log.FilePath}");

        try
        {
            var exe = Environment.ProcessPath;
            if (!string.IsNullOrEmpty(exe) && File.Exists(exe))
                Log.Info($"Exe size: {new FileInfo(exe).Length / (1024 * 1024)} MB");

            // Время от создания процесса ОС до первой строки managed-кода:
            // сюда попадает распаковка single-file, сканирование антивирусом, JIT.
            using var self = Process.GetCurrentProcess();
            Log.Info($"Время до Main (хост single-file / антивирус / JIT): {(DateTime.Now - self.StartTime).TotalMilliseconds:F0} ms");
        }
        catch { }

        ApplicationConfiguration.Initialize();
        Application.SetUnhandledExceptionMode(UnhandledExceptionMode.CatchException);
        Application.ThreadException += (_, e) => Log.Error("Исключение UI-потока", e.Exception);
        AppDomain.CurrentDomain.UnhandledException += (_, e) =>
            Log.Error("Необработанное исключение", e.ExceptionObject as Exception);

        var isUninstall = args.Any(a => a.Equals("--uninstall", StringComparison.OrdinalIgnoreCase));
        var autoUpdate = args.Any(a => a.Equals("--auto-update", StringComparison.OrdinalIgnoreCase));

        var langArgIndex = Array.FindIndex(args, a => a.Equals("--lang", StringComparison.OrdinalIgnoreCase));
        if (langArgIndex >= 0 && langArgIndex + 1 < args.Length) L10n.ApplyOverride(args[langArgIndex + 1]);
        

        var targetArgIndex = Array.FindIndex(args, a => a.Equals("--target", StringComparison.OrdinalIgnoreCase));
        var targetDir = (targetArgIndex >= 0 && targetArgIndex + 1 < args.Length) ? args[targetArgIndex + 1] : null;

        var dirArgIndex = Array.FindIndex(args, a => a.Equals("--dir", StringComparison.OrdinalIgnoreCase));
        var autoUpdateDir = (dirArgIndex >= 0 && dirArgIndex + 1 < args.Length) ? args[dirArgIndex + 1] : null;

        if (autoUpdate)
        {
            isUninstall = false;
            targetDir = autoUpdateDir ?? targetDir;
        }

        Log.Info($"Режим: {(isUninstall ? "uninstall" : autoUpdate ? "auto-update" : "install")}; lang={L10n.Lang}; target={targetDir ?? "(auto)"}");

        // При удалении копируем себя в TEMP, чтобы Uninstall.exe не блокировал папку установки
        if (isUninstall && string.IsNullOrWhiteSpace(targetDir))
        {
            var selfPath = Environment.ProcessPath;
            if (!string.IsNullOrEmpty(selfPath) && File.Exists(selfPath))
            {
                var installDir = Path.GetDirectoryName(selfPath)!;
                var tempCopy = Path.Combine(Path.GetTempPath(), $"FractalLauncher-Uninstall-{Environment.ProcessId}.exe");
                try
                {
                    using (Log.Stage($"Копирование себя в TEMP ({new FileInfo(selfPath).Length / (1024 * 1024)} MB)"))
                        File.Copy(selfPath, tempCopy, true);

                    Process.Start(new ProcessStartInfo
                    {
                        FileName = tempCopy,
                        Arguments = $"--uninstall --target \"{installDir}\"",
                        UseShellExecute = true
                    });
                    Log.Info("Запущена копия из TEMP, исходный процесс завершается.");
                    return;
                }
                catch (Exception ex)
                {
                    Log.Error("Не удалось скопировать себя в TEMP — работаем на месте", ex);
                }
            }
        }

        try
        {
            Application.Run(new InstallerForm(isUninstall, targetDir, autoUpdate));
            Log.Info("Application.Run завершён, выход.");
        }
        catch (Exception ex)
        {
            Log.Error("Фатальное исключение", ex);
            throw;
        }
    }
}
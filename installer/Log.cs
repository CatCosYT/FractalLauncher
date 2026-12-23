using System.Diagnostics;
using System.Text;

namespace FractalInstaller;

internal static class Log
{
    private static readonly object Gate = new();
    private static readonly long StartMs = Environment.TickCount64;

    public static readonly string FilePath =
        Path.Combine(Path.GetTempPath(), "FractalLauncher-Setup.log");

    public static void Init()
    {
        try
        {
            var fi = new FileInfo(FilePath);

            if (fi.Exists && fi.Length > 2 * 1024 * 1024)
                File.Move(FilePath, FilePath + ".old", overwrite: true);
        }
        catch
        {
        }
    }

    public static void Info(string message) => Write("INFO ", message);

    public static void Error(string message, Exception? ex = null)
        => Write("ERROR", ex == null ? message : message + Environment.NewLine + ex);

    public static IDisposable Stage(string name) => new StageScope(name);

    private static void Write(string level, string message)
    {
        try
        {
            var line = $"{DateTime.Now:yyyy-MM-dd HH:mm:ss.fff} " +
                       $"[+{Environment.TickCount64 - StartMs,7} ms] " +
                       $"[{level}] [t{Environment.CurrentManagedThreadId}] {message}{Environment.NewLine}";

            lock (Gate)
                File.AppendAllText(FilePath, line, Encoding.UTF8);
        }
        catch
        {
        }
    }

    private sealed class StageScope : IDisposable
    {
        private readonly string _name;
        private readonly Stopwatch _sw = Stopwatch.StartNew();

        public StageScope(string name)
        {
            _name = name;
            Info($"{_name} ...");
        }

        public void Dispose()
        {
            _sw.Stop();
            Info($"{_name} — {_sw.ElapsedMilliseconds} ms");
        }
    }
}
using System.Globalization;
using System.Text.Json;
using System.Text.RegularExpressions;

namespace FractalInstaller;

internal static class L10n
{
    private static readonly Regex TokenRegex = new(
        @"{{\s*([a-zA-Z0-9_.\-]+)\s*}}",
        RegexOptions.Compiled
    );

    private static readonly Dictionary<string, Dictionary<string, string>> Strings =
        new(StringComparer.OrdinalIgnoreCase)
        {
            ["ru"] = new(StringComparer.OrdinalIgnoreCase)
            {
                ["window.install"] = "Установка Fractal Launcher",
                ["window.update"] = "Обновление Fractal Launcher",
                ["window.uninstall"] = "Удаление Fractal Launcher",

                ["common.back"] = "← Назад",
                ["common.close"] = "Закрыть",
                ["common.launch"] = "Запустить",
                ["common.minimize"] = "Свернуть",
                ["common.closeWin"] = "Закрыть",

                ["eula.title"] = "Лицензионное соглашение",
                ["eula.sub"] = "Пожалуйста, ознакомьтесь с условиями перед продолжением.",
                ["eula.h1"] = "1. Использование",
                ["eula.p1"] = "Программа предоставляется «как есть». Используйте её на свой риск.",
                ["eula.h2"] = "2. Данные",
                ["eula.p2"] = "Программа может хранить пользовательские данные в папке AppData.",
                ["eula.h3"] = "3. Ответственность",
                ["eula.p3"] = "Автор не несёт ответственности за возможный ущерб, связанный с использованием программы.",
                ["eula.h4"] = "4. Принятие",
                ["eula.p4"] = "Продолжая установку, вы принимаете условия данного соглашения.",
                ["eula.accept"] = "Я принимаю условия",
                ["eula.decline"] = "Отклонить",
                ["eula.next"] = "Далее",

                ["action.title"] = "Выберите действие",
                ["action.subFresh"] = "Fractal Launcher не установлен. Выберите установку.",
                ["action.notInstalled"] = "Fractal Launcher не установлен. Выберите установку.",
                ["action.subInstalled"] = "Установлена версия {from}. Выберите действие.",
                ["action.subUpdate"] = "Доступно обновление до версии {to}.",
                ["action.updateFrom"] = "Обновление с версии {from} до {to}",
                ["action.reinstall"] = "Переустановить версию {to}",
                ["action.subRepair"] = "Восстановление перезапишет файлы, профили не пострадают.",
                ["action.subUninstall"] = "Удаление Fractal Launcher и ярлыков с компьютера.",

                ["action.install"] = "Установить",
                ["action.installDesc"] = "Чистая установка приложения",
                ["action.update"] = "Обновить",
                ["action.updateDesc"] = "Обновление до текущей версии",
                ["action.repair"] = "Починить",
                ["action.repairDesc"] = "Восстановить файлы и ярлыки без потери профилей",
                ["action.uninstall"] = "Удалить",
                ["action.uninstallDesc"] = "Удалить Fractal Launcher и ярлыки с компьютера",

                ["path.title"] = "Путь установки",
                ["path.sub"] = "Выберите папку, куда будет установлен Fractal Launcher.",
                ["path.titleUpdate"] = "Обновление",
                ["path.subUpdate"] = "Обновление с версии {from} до {to}. Профили не пострадают.",
                ["path.subReinstall"] = "Переустановка версии {to}. Профили не пострадают.",
                ["path.titleRepair"] = "Восстановление",
                ["path.subRepair"] = "Восстановление перезапишет файлы, профили не пострадают.",
                ["path.browse"] = "Обзор…",
                ["path.desktop"] = "Ярлык на рабочем столе",
                ["path.start"] = "Ярлык в меню «Пуск»",
                ["path.launch"] = "Запустить после установки",
                ["path.space"] = "Требуется {n} МБ",
                ["path.free"] = "Свободно {n} ГБ",
                ["path.submitInstall"] = "Установить",
                ["path.submitUpdate"] = "Обновить",
                ["path.submitRepair"] = "Починить",
                ["path.disk"] = "Требуется: {required} МБ, свободно: {free} МБ",

                ["uninst.title"] = "Удаление",
                ["uninst.sub"] = "Программа будет удалена с этого компьютера.",
                ["uninst.folder"] = "Папка удаления",
                ["uninst.wipeTitle"] = "Удалить пользовательские данные",
                ["uninst.wipeDesc"] = "Также удалить папку с данными в AppData.",
                ["uninst.submit"] = "Удалить",

                ["prog.prepare"] = "Подготовка…",
                ["prog.remove"] = "Удаление…",

                ["done.title"] = "Готово",
                ["done.install"] = "Установка завершена",
                ["done.update"] = "Обновление завершено",
                ["done.repair"] = "Восстановление завершено",
                ["done.uninstall"] = "Удалено",
                ["done.subInstall"] = "Установка успешно завершена.",
                ["done.subUpdate"] = "Обновление до версии {to} завершено.",
                ["done.subRepair"] = "Восстановление завершено.",
                ["done.subUninstall"] = "Fractal Launcher удалён с компьютера.",

                ["err.title"] = "Произошла ошибка",
                ["err.fallback"] = "Неизвестная ошибка.",

                ["webview.fail"] = "Не удалось инициализировать WebView2: {msg}",
                ["browse.title"] = "Выберите папку установки",

                ["be.prepare"] = "Подготовка…",
                ["be.readArchive"] = "Чтение архива…",
                ["be.noPayload"] = "Не найден встроенный архив установки.",
                ["be.unsafePath"] = "Небезопасный путь в архиве: {path}",
                ["be.progress"] = "{word}: {done}/{total}",
                ["be.shortcuts"] = "Создание ярлыков…",
                ["be.finalize"] = "Завершение…",
                ["be.doneUpdate"] = "Обновление до версии {ver} завершено.",
                ["be.doneRepair"] = "Восстановление завершено.",
                ["be.doneInstall"] = "Установка завершена.",

                ["be.wordUpdate"] = "Обновление",
                ["be.wordRepair"] = "Восстановление",
                ["be.wordExtract"] = "Распаковка",

                ["be.uninstClose"] = "Закрытие приложения…",
                ["be.uninstShortcuts"] = "Удаление ярлыков…",
                ["be.uninstFiles"] = "Удаление файлов…",
                ["be.uninstData"] = "Удаление данных…",
                ["be.uninstDone"] = "Удаление завершено."
            },

            ["en"] = new(StringComparer.OrdinalIgnoreCase)
            {
                ["window.install"] = "Install Fractal Launcher",
                ["window.update"] = "Update Fractal Launcher",
                ["window.uninstall"] = "Uninstall Fractal Launcher",

                ["common.back"] = "← Back",
                ["common.close"] = "Close",
                ["common.launch"] = "Launch",
                ["common.minimize"] = "Minimize",
                ["common.closeWin"] = "Close",

                ["eula.title"] = "License Agreement",
                ["eula.sub"] = "Please read the terms before continuing.",
                ["eula.h1"] = "1. Usage",
                ["eula.p1"] = "The software is provided as-is. Use it at your own risk.",
                ["eula.h2"] = "2. Data",
                ["eula.p2"] = "The application may store user data in the AppData folder.",
                ["eula.h3"] = "3. Liability",
                ["eula.p3"] = "The author is not responsible for any damage caused by using this software.",
                ["eula.h4"] = "4. Acceptance",
                ["eula.p4"] = "By continuing the installation, you accept the terms of this agreement.",
                ["eula.accept"] = "I accept the terms",
                ["eula.decline"] = "Decline",
                ["eula.next"] = "Next",

                ["action.title"] = "Choose Action",
                ["action.subFresh"] = "Fractal Launcher is not installed. Choose installation.",
                ["action.notInstalled"] = "Fractal Launcher is not installed. Choose installation.",
                ["action.subInstalled"] = "Version {from} is installed. Choose an action.",
                ["action.subUpdate"] = "An update to version {to} is available.",
                ["action.updateFrom"] = "Update from version {from} to {to}",
                ["action.reinstall"] = "Reinstall version {to}",
                ["action.subRepair"] = "Repair will overwrite files, profiles are kept.",
                ["action.subUninstall"] = "Remove Fractal Launcher and shortcuts from this PC.",

                ["action.install"] = "Install",
                ["action.installDesc"] = "Clean application installation",
                ["action.update"] = "Update",
                ["action.updateDesc"] = "Update to the current version",
                ["action.repair"] = "Repair",
                ["action.repairDesc"] = "Restore files and shortcuts without losing profiles",
                ["action.uninstall"] = "Uninstall",
                ["action.uninstallDesc"] = "Remove Fractal Launcher and shortcuts from this PC",

                ["path.title"] = "Install Path",
                ["path.sub"] = "Choose the folder where Fractal Launcher will be installed.",
                ["path.titleUpdate"] = "Update",
                ["path.subUpdate"] = "Updating from version {from} to {to}. Profiles are kept.",
                ["path.subReinstall"] = "Reinstalling version {to}. Profiles are kept.",
                ["path.titleRepair"] = "Repair",
                ["path.subRepair"] = "Repair will overwrite files, profiles are kept.",
                ["path.browse"] = "Browse…",
                ["path.desktop"] = "Desktop shortcut",
                ["path.start"] = "Start menu shortcut",
                ["path.launch"] = "Launch after installation",
                ["path.space"] = "Requires {n} MB",
                ["path.free"] = "Free {n} GB",
                ["path.submitInstall"] = "Install",
                ["path.submitUpdate"] = "Update",
                ["path.submitRepair"] = "Repair",
                ["path.disk"] = "Required: {required} MB, free: {free} MB",

                ["uninst.title"] = "Uninstall",
                ["uninst.sub"] = "The application will be removed from this computer.",
                ["uninst.folder"] = "Removal folder",
                ["uninst.wipeTitle"] = "Remove user data",
                ["uninst.wipeDesc"] = "Also remove the AppData user data folder.",
                ["uninst.submit"] = "Uninstall",

                ["prog.prepare"] = "Preparing…",
                ["prog.remove"] = "Removing…",

                ["done.title"] = "Done",
                ["done.install"] = "Installation complete",
                ["done.update"] = "Update complete",
                ["done.repair"] = "Repair complete",
                ["done.uninstall"] = "Removed",
                ["done.subInstall"] = "Installation completed successfully.",
                ["done.subUpdate"] = "Update to version {to} completed.",
                ["done.subRepair"] = "Repair completed.",
                ["done.subUninstall"] = "Fractal Launcher has been removed.",

                ["err.title"] = "An error occurred",
                ["err.fallback"] = "Unknown error.",

                ["webview.fail"] = "Failed to initialize WebView2: {msg}",
                ["browse.title"] = "Select installation folder",

                ["be.prepare"] = "Preparing…",
                ["be.readArchive"] = "Reading archive…",
                ["be.noPayload"] = "Embedded installation archive was not found.",
                ["be.unsafePath"] = "Unsafe path in archive: {path}",
                ["be.progress"] = "{word}: {done}/{total}",
                ["be.shortcuts"] = "Creating shortcuts…",
                ["be.finalize"] = "Finalizing…",
                ["be.doneUpdate"] = "Update to version {ver} completed.",
                ["be.doneRepair"] = "Repair completed.",
                ["be.doneInstall"] = "Installation completed.",

                ["be.wordUpdate"] = "Updating",
                ["be.wordRepair"] = "Repairing",
                ["be.wordExtract"] = "Extracting",

                ["be.uninstClose"] = "Closing application…",
                ["be.uninstShortcuts"] = "Removing shortcuts…",
                ["be.uninstFiles"] = "Removing files…",
                ["be.uninstData"] = "Removing data…",
                ["be.uninstDone"] = "Uninstall completed."
            }
        };

    public static string Lang { get; private set; } =
        CultureInfo.CurrentUICulture.TwoLetterISOLanguageName.Equals("ru", StringComparison.OrdinalIgnoreCase)
            ? "ru"
            : "en";

    public static void ApplyOverride(string? lang)
    {
        if (string.IsNullOrWhiteSpace(lang))
            return;

        var normalized = lang.Trim().ToLowerInvariant();

        if (normalized.StartsWith("ru", StringComparison.OrdinalIgnoreCase))
            Lang = "ru";
        else if (normalized.StartsWith("en", StringComparison.OrdinalIgnoreCase))
            Lang = "en";
        else
            Lang = normalized;
    }

    public static string T(string key)
    {
        if (string.IsNullOrWhiteSpace(key))
            return string.Empty;

        if (Strings.TryGetValue(Lang, out var currentTable) &&
            currentTable.TryGetValue(key, out var currentValue))
        {
            return currentValue;
        }

        if (Lang != "en" &&
            Strings.TryGetValue("en", out var fallbackTable) &&
            fallbackTable.TryGetValue(key, out var fallbackValue))
        {
            return fallbackValue;
        }

        Log.Error($"L10n missing key: {key}");
        return key;
    }

    public static string F(string key, params (string Name, string Value)[] args)
    {
        var result = T(key);

        foreach (var (name, value) in args)
        {
            result = result.Replace($"{{{name}}}", value);
        }

        return result;
    }

    public static string FillHtml(string html)
    {
        return TokenRegex.Replace(html, match =>
        {
            var key = match.Groups[1].Value;

            if (key.Equals("i18n.json", StringComparison.OrdinalIgnoreCase))
                return JsonSerializer.Serialize(GetTable()).Replace("</", "<\\/");

            return T(key);
        });
    }

    public static Dictionary<string, string> GetTable()
    {
        var result = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);

        if (Strings.TryGetValue("en", out var english))
        {
            foreach (var kv in english)
                result[kv.Key] = kv.Value;
        }

        if (Lang != "en" && Strings.TryGetValue(Lang, out var current))
        {
            foreach (var kv in current)
                result[kv.Key] = kv.Value;
        }

        return result;
    }
}
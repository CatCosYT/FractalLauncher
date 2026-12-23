using System.Globalization;
using System.Text;
using System.Text.Json;
namespace FractalInstaller;
public static class L10n
{
    public static string Lang { get; private set; } = Detect();
    private static string Detect()
    {
        var two = CultureInfo.CurrentUICulture.TwoLetterISOLanguageName.ToLowerInvariant();
        return two == "ru" ? "ru" : "en";
    }
    public static void ApplyOverride(string? code)
    {
        var c = code?.Trim().ToLowerInvariant();
        if (c == "ru" || c == "en") Lang = c;
    }
    private static readonly Dictionary<string, (string ru, string en)> Table = new()
    {
        ["eula.title"] = ("Пользовательское соглашение", "End-User Agreement"),
        ["eula.sub"] = ("Ознакомьтесь с условиями перед установкой", "Please read the terms before installing"),
        ["eula.h1"] = ("1. Общие положения", "1. General"),
        ["eula.p1"] = ("Настоящее соглашение регулирует порядок использования программы Fractal Launcher. Устанавливая или запуская программу, вы подтверждаете согласие с данными условиями.", "This agreement governs the use of Fractal Launcher. By installing or running the program you accept these terms."),
        ["eula.h2"] = ("2. Сторонние сервисы", "2. Third-party services"),
        ["eula.p2"] = ("Лаунчер загружает компоненты Minecraft, модификации, текстуры и скины через API Mojang, CurseForge, Modrinth, Ely.by и Adoptium. Права на все загружаемые материалы принадлежат их авторам.", "The launcher downloads Minecraft components, mods, textures and skins through the Mojang, CurseForge, Modrinth, Ely.by and Adoptium APIs. All downloaded materials belong to their authors."),
        ["eula.h3"] = ("3. Отказ от гарантий", "3. Disclaimer"),
        ["eula.p3"] = ("Программа предоставляется «как есть» (AS IS). Разработчик не несёт ответственности за совместимость сторонних сборок, модов и сбои сторонних сервисов.", "The software is provided \"as is\". The developer is not liable for compatibility of third-party packs, mods or failures of third-party services."),
        ["eula.h4"] = ("4. Конфиденциальность", "4. Privacy"),
        ["eula.p4"] = ("Все настройки, профили и токены хранятся локально на вашем устройстве и не передаются третьим лицам.", "All settings, profiles and tokens are stored locally on your device and are not shared with third parties."),
        ["eula.accept"] = ("Я принимаю условия соглашения", "I accept the agreement"),
        ["eula.decline"] = ("Отклонить", "Decline"),
        ["eula.next"] = ("Далее", "Next"),
        ["action.title"] = ("Выберите действие", "Choose an action"),
        ["action.subFresh"] = ("Установка новой копии", "Fresh installation"),
        ["action.subInstalled"] = ("Установлено: {from} · папка: {dir}", "Installed: {from} · folder: {dir}"),
        ["action.updateFrom"] = ("Обновить с {from} до {to} без потери профилей", "Update from {from} to {to} without losing profiles"),
        ["action.reinstall"] = ("Переустановить версию {to} без потери профилей", "Reinstall version {to} without losing profiles"),
        ["action.notInstalled"] = ("Fractal Launcher ещё не установлен", "Fractal Launcher is not installed yet"),
        ["action.install"] = ("Установить", "Install"),
        ["action.installDesc"] = ("Установить Fractal Launcher на компьютер", "Install Fractal Launcher on this computer"),
        ["action.update"] = ("Обновить", "Update"),
        ["action.updateDesc"] = ("Обновить лаунчер до новой версии без потери профилей", "Update the launcher without losing profiles"),
        ["action.repair"] = ("Починить", "Repair"),
        ["action.repairDesc"] = ("Восстановить файлы и ярлыки без потери профилей", "Restore files and shortcuts without losing profiles"),
        ["action.uninstall"] = ("Удалить", "Uninstall"),
        ["action.uninstallDesc"] = ("Удалить Fractal Launcher и ярлыки с компьютера", "Remove Fractal Launcher and its shortcuts"),
        ["path.title"] = ("Папка установки", "Installation folder"),
        ["path.sub"] = ("Выберите каталог и ярлыки", "Choose a directory and shortcuts"),
        ["path.browse"] = ("Обзор", "Browse"),
        ["path.space"] = ("Требуется ~{n} MB", "Requires ~{n} MB"),
        ["path.free"] = ("свободно {n} GB", "free {n} GB"),
        ["path.desktop"] = ("Ярлык на рабочем столе", "Desktop shortcut"),
        ["path.start"] = ("Ярлык в меню «Пуск»", "Start menu shortcut"),
        ["path.launch"] = ("Запустить после завершения", "Launch when finished"),
        ["path.submitInstall"] = ("Установить", "Install"),
        ["path.submitUpdate"] = ("Обновить", "Update"),
        ["path.submitRepair"] = ("Починить", "Repair"),
        ["path.titleUpdate"] = ("Обновление", "Update"),
        ["path.subUpdate"] = ("Обновление с {from} до {to}. Профили и настройки сохранятся.", "Updating from {from} to {to}. Profiles and settings are kept."),
        ["path.subReinstall"] = ("Переустановка версии {to}. Профили и настройки сохранятся.", "Reinstalling version {to}. Profiles and settings are kept."),
        ["path.titleRepair"] = ("Восстановление", "Repair"),
        ["path.subRepair"] = ("Подтвердите путь для переустановки файлов", "Confirm the path to reinstall files"),
        ["uninst.title"] = ("Удаление Fractal Launcher", "Uninstall Fractal Launcher"),
        ["uninst.sub"] = ("Программа и ярлыки будут удалены с компьютера. Это действие нельзя отменить.", "The program and shortcuts will be removed from this computer. This cannot be undone."),
        ["uninst.folder"] = ("Папка установки", "Installation folder"),
        ["uninst.wipeTitle"] = ("Удалить профили, моды и настройки", "Delete profiles, mods and settings"),
        ["uninst.wipeDesc"] = ("Полная очистка пользовательских данных. Если оставить выключенным — профили сохранятся.", "Fully erase user data. Leave unchecked to keep your profiles."),
        ["uninst.submit"] = ("Удалить", "Uninstall"),
        ["common.back"] = ("← Назад", "← Back"),
        ["common.close"] = ("Закрыть", "Close"),
        ["common.launch"] = ("Запустить", "Launch"),
        ["common.minimize"] = ("Свернуть", "Minimize"),
        ["common.closeWin"] = ("Закрыть", "Close"),
        ["prog.prepare"] = ("Подготовка...", "Preparing..."),
        ["prog.remove"] = ("Удаление...", "Removing..."),
        ["done.title"] = ("Готово", "Done"),
        ["done.subInstall"] = ("Fractal Launcher установлен", "Fractal Launcher has been installed"),
        ["done.install"] = ("Установлено", "Installed"),
        ["done.update"] = ("Обновлено", "Updated"),
        ["done.repair"] = ("Восстановлено", "Restored"),
        ["done.uninstall"] = ("Удалено", "Uninstalled"),
        ["err.title"] = ("Ошибка", "Error"),
        ["err.fallback"] = ("Не удалось выполнить операцию", "The operation failed"),
        ["be.prepare"] = ("Подготовка...", "Preparing..."),
        ["be.readArchive"] = ("Чтение архива...", "Reading archive..."),
        ["be.wordUpdate"] = ("Обновление", "Updating"),
        ["be.wordRepair"] = ("Восстановление", "Restoring"),
        ["be.wordExtract"] = ("Распаковка", "Extracting"),
        ["be.progress"] = ("{word}: {done} / {total}", "{word}: {done} / {total}"),
        ["be.shortcuts"] = ("Создание ярлыков...", "Creating shortcuts..."),
        ["be.finalize"] = ("Завершение...", "Finishing..."),
        ["be.doneUpdate"] = ("Обновлено до версии {ver}", "Updated to version {ver}"),
        ["be.doneRepair"] = ("Файлы восстановлены", "Files restored"),
        ["be.doneInstall"] = ("Готово к запуску", "Ready to launch"),
        ["be.uninstClose"] = ("Закрытие лаунчера...", "Closing the launcher..."),
        ["be.uninstShortcuts"] = ("Удаление ярлыков...", "Removing shortcuts..."),
        ["be.uninstFiles"] = ("Удаление файлов...", "Removing files..."),
        ["be.uninstData"] = ("Удаление данных...", "Removing data..."),
        ["be.uninstDone"] = ("Программа удалена с компьютера", "The program has been removed"),
        ["be.noPayload"] = ("Внутри установщика отсутствует архив payload.zip.", "payload.zip is missing inside the installer."),
        ["be.unsafePath"] = ("Небезопасный путь в архиве: {path}", "Unsafe path in archive: {path}"),
        ["webview.fail"] = ("Не удалось запустить интерфейс WebView2: {msg}\nУстановите Microsoft Edge WebView2 Runtime.", "Failed to start the WebView2 interface: {msg}\nPlease install Microsoft Edge WebView2 Runtime."),
        ["browse.title"] = ("Выберите папку для установки FractalLauncher", "Choose a folder for Fractal Launcher"),
    };
    public static string T(string key)
    {
        if (!Table.TryGetValue(key, out var v)) return key;
        return Lang == "ru" ? v.ru : v.en;
    }
    public static string F(string key, params (string name, string value)[] args)
    {
        var s = T(key);
        foreach (var (name, value) in args) s = s.Replace("{" + name + "}", value);
        return s;
    }
    public static string FillHtml(string html)
    {
        var sb = new StringBuilder(html);
        foreach (var kv in Table) sb.Replace("{{" + kv.Key + "}}", Lang == "ru" ? kv.Value.ru : kv.Value.en);
        var js = new Dictionary<string, string>();
        foreach (var kv in Table) if (kv.Value.ru.Contains('{') || kv.Value.en.Contains('{')) js[kv.Key] = T(kv.Key);
        sb.Replace("{{i18n.json}}", JsonSerializer.Serialize(js));
        return sb.ToString();
    }
}
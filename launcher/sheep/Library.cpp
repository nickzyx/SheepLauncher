// SPDX-License-Identifier: GPL-3.0-only

#include "Library.h"

#include <fcntl.h>
#include <sys/file.h>  // IWYU pragma: keep
#include <sys/stat.h>
#include <unistd.h>
#include <QCryptographicHash>
#include <QDirIterator>
#include <QFile>
#include <QFileInfo>
#include <QIcon>
#include <QImage>
#include <QJsonArray>
#include <QPixmap>
#include <QPointer>
#include <QRegularExpression>
#include <QSet>
#include <QTemporaryDir>
#include <QUuid>
#include <QtConcurrentRun>
#include <algorithm>
#include <utility>
#include "Application.h"
#include "BuildConfig.h"
#include "FileDescriptor.h"
#include "FileSystem.h"
#include "FtbAppImport.h"
#include "InstanceArchive.h"
#include "InstanceContent.h"
#include "InstanceCopyPrefs.h"
#include "InstanceCopyTask.h"
#include "InstanceDownloads.h"
#include "InstanceIcons.h"
#include "InstanceList.h"
#include "InstanceSettings.h"
#include "InstanceSort.h"
#include "InstanceUpload.h"
#include "InstanceVersions.h"
#include "MMCTime.h"
#include "NullInstance.h"
#include "PackCatalog.h"
#include "meta/Index.h"
#include "minecraft/ModLoaderType.h"
#include "minecraft/PackProfile.h"
#include "minecraft/VanillaInstanceCreationTask.h"
#include "minecraft/auth/AccountList.h"
#include "net/MetaCacheSink.h"
#include "net/NetJob.h"
#include "settings/INISettingsObject.h"

#ifdef Q_OS_MACOS
#include "InstanceImportTask.h"
#include "Json.h"
#include "archive/ArchiveReader.h"
#include "minecraft/ShortcutUtils.h"
#include "minecraft/launch/MinecraftTarget.h"
#include "modplatform/modrinth/ModrinthInstanceCreationTask.h"
#endif

namespace Sheep {

InstanceLock::InstanceLock(const QString& path)
    : m_descriptor(openFile(QFile::encodeName(path).constData(), O_RDONLY | O_DIRECTORY | O_CLOEXEC | O_NOFOLLOW))
{
    if (m_descriptor != -1 && ::flock(m_descriptor, LOCK_EX | LOCK_NB) == -1) {
        ::close(m_descriptor);
        m_descriptor = -1;
    }
}

InstanceLock::~InstanceLock()
{
    if (m_descriptor != -1) {
        ::close(m_descriptor);
    }
}

bool InstanceLock::identity(struct stat& info) const
{
    return ::fstat(m_descriptor, &info) == 0;
}

bool InstanceLock::matches(const QString& path) const
{
    struct stat locked = {};
    struct stat current = {};
    return !path.isEmpty() && ::fstat(m_descriptor, &locked) == 0 && ::lstat(QFile::encodeName(path).constData(), &current) == 0 &&
           locked.st_dev == current.st_dev && locked.st_ino == current.st_ino;
}

namespace {

QString defaultInstanceIcon()
{
    return QStringLiteral("grass");
}

bool isBuiltInIcon(const QString& key)
{
    return key == defaultInstanceIcon();
}

QString ownedInstancePath(const MinecraftInstance& instance)
{
    const QFileInfo folder(instance.instanceRoot());
    const auto parent = folder.absoluteDir().canonicalPath();
    const auto dataRoot = QDir::current().canonicalPath();
    // Additional instance roots can point outside the isolated Sheep library.
    if (dataRoot.isEmpty() || !parent.startsWith(dataRoot + "/") || !APPLICATION->instances()->instanceDirs().contains(parent) ||
        folder.isSymLink() || !folder.isDir()) {
        return {};
    }
    auto path = folder.canonicalFilePath();
    const QFileInfo config(FS::PathCombine(path, "instance.cfg"));
    if (path.isEmpty() || config.isSymLink() || !config.isFile()) {
        return {};
    }
    return path;
}

// Shortcut paths come from instance.cfg. Never let an imported instance point
// Prism's shortcut cleanup at an unrelated file or application.
bool ownsShortcut(const MinecraftInstance& instance, const ShortcutData& shortcut)
{
    const QFileInfo path(shortcut.filePath);
    if (!path.isAbsolute() || path.isSymLink() || instance.uuid().isEmpty()) {
        return false;
    }
#ifdef Q_OS_MACOS
    if (!path.isDir() || path.suffix() != "app") {
        return false;
    }
    const QFileInfo script(QDir(path.filePath()).filePath("Contents/MacOS/Run.command"));
    if (script.canonicalFilePath() != path.canonicalFilePath() + "/Contents/MacOS/Run.command") {
        return false;
    }
    const auto arguments = FS::quoteShortcutArgs({ "--launch", instance.uuid() });
    // Both the original Prism script and the current writer put --launch first.
    const QRegularExpression command(QStringLiteral(R"re(\A#!/bin/bash\n(?:exec )?"(?:[^"\\\r\n]|\\[^\r\n])*" %1(?: |\n))re")
                                         .arg(QRegularExpression::escape(arguments)));
#else
    if (path.suffix() != "desktop") {
        return false;
    }
    const auto& script = path;
    const auto arguments = QString("--launch %1").arg(instance.uuid());
#endif
    constexpr qint64 maxScriptBytes = qint64{ 64 } * 1024;
    QFile file(script.filePath());
    if (!script.isFile() || script.size() > maxScriptBytes || !file.open(QIODevice::ReadOnly)) {
        return false;
    }
#ifdef Q_OS_MACOS
    const auto scriptText = QString::fromUtf8(file.read(maxScriptBytes));
    const auto dataArgs = FS::quoteShortcutArgs({ "--data", QDir::current().canonicalPath() });
    return command.match(scriptText).hasMatch() && scriptText.endsWith(" " + dataArgs + "\n");
#else
    return file.read(maxScriptBytes).contains(arguments.toUtf8());
#endif
}

constexpr qsizetype g_maxDetailEntries = 128;
constexpr qsizetype g_maxNoteReadBytes = qsizetype{ 2 } * 1024 * 1024;
constexpr qsizetype g_maxNoteWriteBytes = (1024 * 1024) - 4096;
constexpr qsizetype g_maxLogBytes = qsizetype{ 256 } * 1024;
constexpr int g_readDirectoryFlags = O_RDONLY | O_DIRECTORY | O_CLOEXEC | O_NOFOLLOW;

bool readInstanceConfig(const QString& folder, INIFile& config, QByteArray& bytes)
{
    if (folder.isEmpty()) {
        return false;
    }
    const auto path = FS::PathCombine(folder, "instance.cfg");
    QFile file;
    const int fd = openFile(QFile::encodeName(path).constData(), O_RDONLY | O_CLOEXEC | O_NOFOLLOW | O_NONBLOCK);
    if (fd < 0) {
        return false;
    }
    if (!file.open(fd, QIODevice::ReadOnly, QFileDevice::AutoCloseHandle)) {
        ::close(fd);
        return false;
    }
    struct stat info = {};
    if (::fstat(fd, &info) != 0 || !S_ISREG(info.st_mode)) {
        return false;
    }
    bytes = file.readAll();
    return !bytes.isEmpty() && file.error() == QFileDevice::NoError && config.loadFile(bytes);
}

QString noteRevision(const QByteArray& notes)
{
    return QString::fromLatin1(QCryptographicHash::hash(notes, QCryptographicHash::Sha256).toHex());
}

QString ownedGamePath(const MinecraftInstance& instance)
{
    const auto instancePath = ownedInstancePath(instance);
    const QFileInfo game(instance.gameRoot());
    if (instancePath.isEmpty() || game.absoluteDir().canonicalPath() != instancePath || game.isSymLink() ||
        (game.exists() && !game.isDir())) {
        return {};
    }
    return FS::PathCombine(instancePath, game.fileName());
}

class CopySource final : public NullInstance {
   public:
    CopySource(const QString& path, QString gameRoot)
        : NullInstance(APPLICATION->settings(), std::make_unique<INISettingsObject>(FS::PathCombine(path, "instance.cfg")), path)
        , m_gameRoot(std::move(gameRoot))
    {}

    QString gameRoot() const override { return m_gameRoot; }

   private:
    QString m_gameRoot;
};

QFileInfoList contentEntries(const QString& gamePath, const QString& subfolder, QDir::Filter type)
{
    const QFileInfo directory(FS::PathCombine(gamePath, subfolder));
    if (!directory.isDir() || directory.isSymLink() || directory.canonicalFilePath() != directory.absoluteFilePath()) {
        return {};
    }
    return QDir(directory.absoluteFilePath()).entryInfoList(type | QDir::NoSymLinks | QDir::NoDotAndDotDot, QDir::Name | QDir::IgnoreCase);
}

QString latestLog(const QString& gamePath)
{
    const int game = openFile(QFile::encodeName(gamePath).constData(), g_readDirectoryFlags);
    if (game == -1) {
        return {};
    }
    const int logs = openFileAt(game, "logs", g_readDirectoryFlags);
    ::close(game);
    if (logs == -1) {
        return {};
    }
    const int file = openFileAt(logs, "latest.log", O_RDONLY | O_NOFOLLOW | O_CLOEXEC | O_NONBLOCK);
    ::close(logs);
    if (file == -1) {
        return {};
    }

    struct stat info = {};
    QByteArray output;
    if (::fstat(file, &info) == 0 && S_ISREG(info.st_mode) && info.st_nlink == 1) {
        const auto offset = qMax<off_t>(0, info.st_size - g_maxLogBytes);
        output.resize(g_maxLogBytes);
        const auto readSize = ::pread(file, output.data(), g_maxLogBytes, offset);
        output.resize(qMax<ssize_t>(0, readSize));
    }
    ::close(file);

    auto text = QString::fromUtf8(output);
    // Keep text line breaks and tabs, but avoid binary control characters in JSON.
    text.removeIf([](QChar c) { return c.category() == QChar::Other_Control && c != '\n' && c != '\r' && c != '\t'; });
    return text;
}

bool containsSymlink(const QString& path)
{
    QDirIterator entries(path, QDir::AllEntries | QDir::Hidden | QDir::System | QDir::NoDotAndDotDot, QDirIterator::Subdirectories);
    while (entries.hasNext()) {
        entries.next();
        if (entries.fileInfo().isSymLink()) {
            return true;
        }
    }
    return false;
}

}  // namespace

std::shared_ptr<InstanceLock> Library::lockInstance(const QString& id, QString& error)
{
    const auto* instance = APPLICATION->instances()->getInstanceById(id);
    if (!instance || instance->id() != id || instance->isRunning()) {
        error = tr("Unknown or running instance.");
        return {};
    }
    const auto path = ownedInstancePath(*instance);
    if (path.isEmpty() || ownedGamePath(*instance).isEmpty()) {
        error = tr("The instance must be a regular directory inside the SheepLauncher library.");
        return {};
    }
    auto lock = std::make_shared<InstanceLock>(path);
    if (!lock->acquired()) {
        error = tr("The instance is locked or its directory cannot be accessed.");
        return {};
    }
    return lock;
}

QJsonArray Library::instances(bool withoutDays, const QJsonArray& customIcons)
{
    QSet<QString> customIconKeys;
    customIconKeys.reserve(customIcons.size());
    for (const auto& icon : customIcons) {
        customIconKeys.insert(icon.toObject().value("key").toString());
    }

    QJsonArray result;
    const auto* list = APPLICATION->instances();
    const auto destination = FS::statFS(FS::PathCombine(list->primaryDir(), ".tmp"));
    QList<MinecraftInstance*> ordered;
    ordered.reserve(list->count());
    for (int i = 0; i < list->count(); ++i) {
        ordered.append(list->at(i));
    }

    const auto mode = APPLICATION->settings()->get("InstSortMode").toString();
    const InstanceSort sort;
    std::ranges::stable_sort(ordered, [&](const auto* left, const auto* right) { return sort.lessThan(*left, *right, mode); });

    for (auto* instance : std::as_const(ordered)) {
        auto* profile = instance->getPackProfile();
        auto* settings = instance->settings();
        const auto memoryOverride = settings->get("OverrideMemory").toBool();
        const auto memoryValue = [settings, memoryOverride](const QString& key) {
            return memoryOverride ? QJsonValue(settings->get(key).toInt()) : QJsonValue(QJsonValue::Null);
        };
        QString lockError;
        const bool locked = !lockInstance(instance->id(), lockError);
        // Reading the stored version loads the local component index without resolving downloads.
        const auto version = profile->storedComponentVersion("net.minecraft");
        const auto pinnedAccount = instanceAccountId(*instance);
        const auto playtime = qMax<qint64>(0, instance->totalTimePlayed());
        const bool launchMaximized = settings->get("LaunchMaximized").toBool();
        QJsonValue windowSize(QJsonValue::Null);
        if (settings->get("OverrideWindow").toBool() && !launchMaximized) {
            const int width = settings->get("MinecraftWinWidth").toInt();
            const int height = settings->get("MinecraftWinHeight").toInt();
            if (width > 0 && height > 0) {
                windowSize = QJsonArray{ width, height };
            }
        }
        const auto installed = profile->getModLoaders();
        const auto filesystem = FS::statFS(instance->instanceRoot());
        const bool canLink = FS::canLinkOnFS(filesystem) && FS::canLinkOnFS(destination);
        const bool sameVolume = filesystem.rootPath == destination.rootPath;
        QJsonArray loaders;
        for (const auto loader : ModLoaderType::all()) {
            if (installed.contains(loader)) {
                loaders.append(loader.toString());
            }
        }
        result.append(QJsonObject{
            { "id", instance->id() },
            { "uuid", instance->uuid() },
            { "name", instance->name() },
            { "path", QDir(instance->instanceRoot()).absolutePath() },
            { "gameRoot", ownedGamePath(*instance) },
            { "group", list->getInstanceGroup(instance->id()) },
            { "lastLaunch", qMax<qint64>(0, instance->lastLaunch()) },
            { "version", version },
            { "icon", customIconKeys.contains(instance->iconKey()) ? instance->iconKey() : defaultInstanceIcon() },
            { "loaders", loaders },
            { "instanceAccountId", pinnedAccount ? QJsonValue(*pinnedAccount) : QJsonValue(QJsonValue::Null) },
            { "showGameTime", settings->get("ShowGameTime").toBool() },
            { "countGameTime", settings->get("CountGameTime").toBool() },
            { "playtimeSeconds", playtime },
            { "playtimeLabel", Time::prettifyDuration(playtime, withoutDays) },
            { "lastPlaytimeSeconds", qMax<qint64>(0, instance->lastTimePlayed()) },
            { "maxMiB", memoryValue("MaxMemAlloc") },
            { "minMiB", memoryValue("MinMemAlloc") },
            { "windowSize", windowSize },
            { "launchMaximized", launchMaximized },
            { "overrideConsole", settings->get("OverrideConsole").toBool() },
            { "showConsole", settings->get("ShowConsole").toBool() },
            { "showConsoleOnError", settings->get("ShowConsoleOnError").toBool() },
            { "autoCloseConsole", settings->get("AutoCloseConsole").toBool() },
            { "locked", locked },
            { "running", instance->isRunning() },
            { "fileSystem", FS::getFilesystemTypeName(filesystem.fsType) },
            { "canLink", canLink },
            { "canHardLink", canLink && sameVolume },
            { "canClone", sameVolume && FS::canCloneOnFS(filesystem) && FS::canCloneOnFS(destination) },
        });
    }
    return result;
}

#ifdef Q_OS_MACOS
namespace {

bool shortcutText(const QJsonValue& value, qsizetype maxLength)
{
    const auto text = value.toString();
    return value.isString() && !text.trimmed().isEmpty() && text.size() <= maxLength &&
           std::ranges::none_of(text, [](QChar character) { return character.category() == QChar::Other_Control; });
}

QString shortcutDirectory(QString path, bool mayCreate)
{
    if (!QDir::isAbsolutePath(path) || path.contains(QChar::Null) || path.split('/').contains("..")) {
        return {};
    }
    path = QDir::cleanPath(path);
    // These system aliases are also returned by native file pickers.
    if (path == "/var" || path == "/tmp" || path.startsWith("/var/") || path.startsWith("/tmp/")) {
        path.prepend("/private");
    }

    for (QFileInfo entry(path);; entry = QFileInfo(entry.absolutePath())) {
        if (entry.isSymLink()) {
            return {};
        }
        if (entry.exists()) {
            if (entry.isDir() && entry.isWritable() && entry.canonicalFilePath() == entry.absoluteFilePath()) {
                return path;
            }
            return {};
        }
        if (!mayCreate || entry.absoluteFilePath() == "/") {
            return {};
        }
    }
}

QString applicationsShortcutDirectory()
{
    const auto base = FS::getApplicationsDir();
    if (base.isEmpty()) {
        return {};
    }
    const auto directory = QStringLiteral("Sheep Launcher Instances");
    auto path = shortcutDirectory(FS::PathCombine(base, directory), true);
    if (!path.isEmpty() || base == QDir::home().filePath("Applications")) {
        return path;
    }
    return shortcutDirectory(QDir::home().filePath("Applications/" + directory), true);
}

QJsonArray shortcutWorlds(MinecraftInstance* instance, QString& error)
{
    QJsonArray worlds;
    if (!instanceHasTrait(instance, QStringLiteral("feature:is_quick_play_singleplayer"))) {
        return worlds;
    }

    // Sheep's world editor reads Prism level metadata with bounded, no-follow file access.
    const auto listing = instanceContent(instance, { { "section", "worlds" } }, error);
    for (const auto& value : listing.value("items").toArray()) {
        const auto item = value.toObject();
        if (shortcutText(item.value("id"), 255)) {
            worlds.append(QJsonObject{ { "name", item.value("name") }, { "folder", item.value("id") } });
        }
    }
    return worlds;
}

}  // namespace
#endif

QJsonObject Library::shortcutOptions(const QString& id, QString& error)
{
#ifdef Q_OS_MACOS
    const auto lock = lockInstance(id, error);
    if (!lock) {
        return {};
    }
    auto* instance = APPLICATION->instances()->getInstanceById(id);
    // An unreadable saves directory does not prevent creating plain or server shortcuts.
    QString worldError;
    const auto worlds = shortcutWorlds(instance, worldError);
    return {
        { "desktop", !shortcutDirectory(FS::getDesktopDir(), false).isEmpty() },
        { "applications", !applicationsShortcutDirectory().isEmpty() },
        { "worlds", worlds },
    };
#else
    Q_UNUSED(id);
    error = tr("Instance shortcuts are supported on macOS.");
    return {};
#endif
}

QJsonObject Library::shortcut(const QString& id, const QJsonObject& params, QString& error)
{
#ifdef Q_OS_MACOS
    const auto lock = lockInstance(id, error);
    if (!lock) {
        return {};
    }
    auto* instance = APPLICATION->instances()->getInstanceById(id);
    static const QRegularExpression s_uuidPattern(QStringLiteral("\\A[0-9a-fA-F]{32}\\z"));
    if (!s_uuidPattern.match(instance->uuid()).hasMatch()) {
        error = tr("The instance has an invalid shortcut ID.");
        return {};
    }
    const auto* const list = APPLICATION->instances();
    for (int i = 0; i < list->count(); ++i) {
        const auto* other = list->at(i);
        if (other->id() != id && other->uuid() == instance->uuid()) {
            error = tr("More than one instance has this shortcut ID.");
            return {};
        }
    }
    const auto name = params.value("name").toString().trimmed();
    if (!shortcutText(params.value("name"), 128) || name == "." || name == "..") {
        error = tr("Enter a shortcut name of up to 128 characters.");
        return {};
    }
    auto fileName = FS::RemoveInvalidFilenameChars(name);
    if (fileName.endsWith(".app", Qt::CaseInsensitive)) {
        fileName.chop(4);
    }
    if (fileName.isEmpty() || fileName == "." || fileName == ".." || QFile::encodeName(fileName).size() > 251) {
        error = tr("The shortcut name cannot be used as a macOS application filename.");
        return {};
    }

    const auto destination = params.value("destination").toString();
    ShortcutTarget target{};
    QString directory;
    if (destination == "desktop") {
        target = ShortcutTarget::Desktop;
        directory = shortcutDirectory(FS::getDesktopDir(), false);
    } else if (destination == "applications") {
        target = ShortcutTarget::Applications;
        directory = applicationsShortcutDirectory();
    } else if (destination == "other") {
        target = ShortcutTarget::Other;
        directory = shortcutDirectory(params.value("directory").toString(), false);
    } else {
        error = tr("Choose Desktop, Applications, or another folder for the shortcut.");
        return {};
    }
    if (directory.isEmpty()) {
        error = tr("The shortcut destination must be a writable folder without symbolic links.");
        return {};
    }

    const QFileInfo frontend(qEnvironmentVariable("SHEEP_FRONTEND_EXECUTABLE"));
    const auto executable = frontend.canonicalFilePath();
    const auto data = QDir::current().canonicalPath();
    if (!frontend.isAbsolute() || !frontend.isFile() || !frontend.isExecutable() || executable.isEmpty() || executable.contains('\r') ||
        executable.contains('\n') || data.isEmpty()) {
        error = tr("Could not locate the Sheep Launcher executable or its data directory.");
        return {};
    }

    const auto requestedIcon = params.value("icon");
    if (!requestedIcon.isUndefined() && !requestedIcon.isString()) {
        error = tr("Choose a built-in or installed custom icon for the shortcut.");
        return {};
    }
    const auto icon = loadCustomInstanceIcon(requestedIcon.toString(instance->iconKey()));
    const QIcon artwork(icon.isNull() ? QIcon(QStringLiteral(":/icons/sheep/instances/grass.png")) : QIcon(QPixmap::fromImage(icon)));
    if (artwork.isNull()) {
        error = tr("Could not load the shortcut icon.");
        return {};
    }

    QStringList args;
    if (params.contains("quickPlay")) {
        const auto quickPlay = params.value("quickPlay").toObject();
        const auto type = quickPlay.value("type").toString();
        const auto value = quickPlay.value("value").toString();
        if (type == "world" && shortcutText(quickPlay.value("value"), 255)) {
            const auto worlds = shortcutWorlds(instance, error);
            if (!error.isEmpty()) {
                return {};
            }
            if (std::ranges::none_of(worlds,
                                     [&value](const QJsonValue& world) { return world.toObject().value("folder").toString() == value; })) {
                error = tr("Choose a world supported by this instance's version of Minecraft.");
                return {};
            }
            args << "--world" << value;
        } else if (type == "server" && shortcutText(quickPlay.value("value"), 255) && !value.contains('/') && !value.contains('\\') &&
                   !value.contains('@') && std::ranges::none_of(value, [](QChar character) { return character.isSpace(); }) &&
                   !MinecraftTarget::parse(value, false).address.isEmpty()) {
            args << "--server" << value;
        } else {
            error = tr("Choose an existing world or enter a server address for Quick Play.");
            return {};
        }
    }
    if (params.contains("profileId")) {
        const auto profileId = params.value("profileId").toString();
        static const QRegularExpression s_idPattern(QStringLiteral("\\A[0-9a-f]{32}\\z"));
        const auto* accounts = APPLICATION->accounts();
        const int index =
            accounts && s_idPattern.match(profileId).hasMatch() ? accounts->findAccountByProfileId(profileId, Qt::CaseInsensitive) : -1;
        if (index < 0) {
            error = tr("Choose a saved Minecraft account for the shortcut.");
            return {};
        }
        args << "--profile" << profileId;
    }
    args << "--data" << data;

    if (target == ShortcutTarget::Applications && (!QDir().mkpath(directory) || shortcutDirectory(directory, false) != directory)) {
        error = tr("Could not create the Sheep Launcher Instances folder in Applications.");
        return {};
    }
    const auto path = ShortcutUtils::createMacInstanceShortcut(
        { .instance = instance, .name = name, .extraArgs = args, .target = target }, FS::PathCombine(directory, fileName), executable,
        error, "local.sheeplauncher.SheepLauncher.shortcut." + QUuid::createUuid().toString(QUuid::WithoutBraces), artwork);
    if (path.isEmpty()) {
        return {};
    }
    return { { "path", path } };
#else
    Q_UNUSED(id);
    Q_UNUSED(params);
    error = tr("Instance shortcuts are supported on macOS.");
    return {};
#endif
}

namespace {
bool validLabel(const QJsonValue& value, bool allowEmpty = false)
{
    const auto text = value.toString().trimmed();
    static const QRegularExpression s_controls(QStringLiteral("[\\x00-\\x1f]"));
    return value.isString() && (allowEmpty || !text.isEmpty()) && text.size() <= 128 && !text.contains(s_controls);
}

}  // namespace

QJsonArray Library::groups()
{
    return QJsonArray::fromStringList(APPLICATION->instances()->getGroups());
}

QJsonObject Library::groupIcons()
{
    auto* list = APPLICATION->instances();
    QJsonObject icons;
    for (const auto& group : list->getGroups()) {
        const auto icon = list->getGroupIconKey(group);
        if (!group.isEmpty() && !icon.isEmpty()) {
            icons.insert(group, icon);
        }
    }
    return icons;
}

QJsonObject Library::details(const QString& id, QString& error)
{
    const auto* instance = APPLICATION->instances()->getInstanceById(id);
    const auto gamePath = instance && instance->id() == id ? ownedGamePath(*instance) : QString{};
    if (gamePath.isEmpty()) {
        error = tr("Unknown instance or unsafe game directory.");
        return {};
    }

    QJsonArray mods;
    for (const auto& entry : contentEntries(gamePath, "mods", QDir::Files)) {
        const auto name = entry.fileName();
        const bool enabled = entry.suffix() != "disabled";
        const auto extension = QFileInfo(enabled ? name : entry.completeBaseName()).suffix().toLower();
        if (extension == "jar" || extension == "zip" || extension == "litemod") {
            mods.append(QJsonObject{ { "name", name }, { "enabled", enabled } });
            if (mods.size() == g_maxDetailEntries) {
                break;
            }
        }
    }

    QJsonArray worlds;
    for (const auto& entry : contentEntries(gamePath, "saves", QDir::Dirs)) {
        const QFileInfo level(FS::PathCombine(entry.absoluteFilePath(), "level.dat"));
        if (level.isFile() && !level.isSymLink()) {
            worlds.append(entry.fileName());
            if (worlds.size() == g_maxDetailEntries) {
                break;
            }
        }
    }

    QJsonArray screenshots;
    for (const auto& entry : contentEntries(gamePath, "screenshots", QDir::Files)) {
        const auto extension = entry.suffix().toLower();
        if (extension == "png" || extension == "jpg" || extension == "jpeg" || extension == "gif" || extension == "webp") {
            screenshots.append(entry.fileName());
            if (screenshots.size() == g_maxDetailEntries) {
                break;
            }
        }
    }

    INIFile config;
    QByteArray bytes;
    if (!readInstanceConfig(ownedInstancePath(*instance), config, bytes)) {
        error = tr("Could not read the instance configuration.");
        return {};
    }
    const auto notes = config.get("notes", QString{}).toString();
    const auto noteBytes = notes.toUtf8();
    const auto notesComplete = noteBytes.size() <= g_maxNoteReadBytes;
    return {
        { "notes", notesComplete ? notes : QString{} },
        { "notesComplete", notesComplete },
        { "notesRevision", notesComplete ? noteRevision(noteBytes) : QString{} },
        { "mods", mods },
        { "worlds", worlds },
        { "screenshots", screenshots },
        { "latestLog", latestLog(gamePath) },
    };
}

void Library::editor(const QString& method, const QJsonObject& params, Reply reply)
{
    const auto id = params.value("instanceId").toString();
    if (method == "instances.versions.downloadStatus" || method == "instances.versions.cancelDownload") {
        const auto operation = m_versionDownloads.value(id);
        if (!operation) {
            reply({}, {});
            return;
        }
        if (method == "instances.versions.cancelDownload") {
            operation->cancelRequested = true;
            const auto task = operation->task;
            if (!operation->resolving && task && task->isRunning() && task->canAbort()) {
                task->abort();
            }
            reply({}, {});
            return;
        }
        QString message;
        if (operation->cancelRequested) {
            message = tr("Canceling download…");
        } else if (operation->resolving) {
            message = tr("Resolving components…");
        } else {
            message = tr("Downloading Minecraft files (%1 of %2)…")
                          .arg(operation->totalSteps - operation->steps.size())
                          .arg(operation->totalSteps);
        }
        reply({ { "message", message } }, {});
        return;
    }
    auto* instance = APPLICATION->instances()->getInstanceById(id);
    const auto gamePath = instance && instance->id() == id ? ownedGamePath(*instance) : QString{};
    if (!instance || gamePath.isEmpty()) {
        reply({}, tr("Unknown instance or unsafe game directory."));
        return;
    }

    if (method == "instances.versions.downloadAll") {
        startVersionDownload(instance, std::move(reply));
        return;
    }

    if (method == "instances.versions.openFolder") {
        const auto folder = params.value("folder").toString();
        QString path;
        if (folder == "minecraft") {
            path = gamePath;
        } else if (folder == "libraries") {
            path = instance->getLocalLibraryPath();
        } else {
            reply({}, tr("Choose Minecraft or local libraries."));
            return;
        }

        const auto root = ownedInstancePath(*instance);
        QFileInfo directory(path);
        if (root.isEmpty() || directory.absoluteDir().canonicalPath() != root || directory.isSymLink()) {
            reply({}, tr("The selected folder is a link or is outside this instance."));
            return;
        }
        if (!directory.exists()) {
            QDir(root).mkdir(directory.fileName());
            directory.refresh();
        }
        if (!directory.isDir() || directory.isSymLink() || directory.canonicalFilePath() != FS::PathCombine(root, directory.fileName())) {
            reply({}, tr("Could not access the selected instance folder."));
            return;
        }
        reply({ { "path", directory.canonicalFilePath() } }, {});
        return;
    }

    if (method == "java.test") {
        testInstanceJava(instance, params, this, std::move(reply));
        return;
    }
    if (method == "instances.servers.status") {
        pingInstanceServers(instance, this, std::move(reply));
        return;
    }
    if (method == "instances.content.uploadOptions" || method == "instances.content.upload") {
        instanceUpload(instance, params, method == "instances.content.upload", this, std::move(reply));
        return;
    }
    if (method == "instances.java.catalog") {
        catalog.javaCatalog(params, instance, std::move(reply));
        return;
    }

    const bool write = method.endsWith(".update");
    const bool settings = method.startsWith("instances.settings");
    if (params.contains(settings ? "changes" : "action") != write ||
        (write && (settings ? !params.value("changes").isObject() : params.value("action").toString().isEmpty()))) {
        reply({}, tr("Invalid instance editor request."));
        return;
    }

    if (method == "instances.versions.catalog") {
        loadInstanceVersionCatalog(instance, params, std::move(reply));
        return;
    }

    QString error;
    std::shared_ptr<InstanceLock> lock;
    if (write) {
        lock = lockInstance(id, error);
        if (!lock) {
            reply({}, error);
            return;
        }
    }
    if (method.startsWith("instances.downloads")) {
        // Network requests outlive this dispatch. Retain the exclusive instance
        // lock through publication, then release it before the client refreshes.
        ++m_pendingEdits;
        instanceDownloads(instance, params, this,
                          [this, reply = std::move(reply), lock = std::move(lock)](QJsonObject result, QString failure) mutable {
                              --m_pendingEdits;
                              lock.reset();
                              reply(std::move(result), std::move(failure));
                          });
        return;
    }
    QJsonObject result;
    if (settings) {
        result = instanceSettings(instance, params, error);
    } else if (method.startsWith("instances.content")) {
        result = instanceContent(instance, params, error);
    } else {
        result = instanceVersions(instance, params, error);
        const auto action = params.value("action").toString();
        const bool reload = action == "reload";
        // Prism resolves the new component graph asynchronously. Retain the
        // same writer lock as launch and downloads until it is safe to refresh.
        if (error.isEmpty() && write && (reload || action == "set")) {
            const auto task = instance->getPackProfile()->getCurrentTask();
            if (task && !task->isFinished()) {
                ++m_pendingEdits;
                connect(
                    task.get(), &Task::finished, this,
                    [this, task, reload, guard = QPointer<MinecraftInstance>(instance), lock = std::move(lock),
                     reply = std::move(reply)] mutable {
                        --m_pendingEdits;
                        if (!guard) {
                            reply({}, tr("The instance was removed while resolving versions."));
                            return;
                        }
                        guard->saveNow();
                        if (guard->getPackProfile()->hasExternalChanges()) {
                            lock.reset();
                            reply({}, tr("The component profile changed while resolving versions. Reload Components to try again."));
                            return;
                        }
                        QString error;
                        auto snapshot = instanceVersions(guard, {}, error);
                        if (!task->wasSuccessful()) {
                            const auto failure = reload ? tr("Could not resolve the reloaded components. %1")
                                                        : tr("Version saved. Sheep could not resolve its dependencies. %1");
                            snapshot.insert("warning", failure.arg(task->failReason()));
                        }
                        lock.reset();
                        reply(snapshot, error);
                    },
                    Qt::SingleShotConnection);
                return;
            }
        }
    }
    reply(result, error);
}

void Library::startVersionDownload(MinecraftInstance* instance, Reply reply)
{
    if (!APPLICATION->accounts()->anyAccountIsValid()) {
        reply({}, tr("Add a Microsoft account that owns Minecraft to download its files."));
        return;
    }
    QString error;
    const auto id = instance->id();
    if (m_versionDownloads.contains(id)) {
        reply({}, tr("Minecraft files are already downloading for this instance."));
        return;
    }
    auto lock = lockInstance(id, error);
    if (!lock) {
        reply({}, error);
        return;
    }
    const auto operation = std::make_shared<VersionDownload>();
    operation->instance = instance;
    operation->lock = std::move(lock);
    operation->reply = std::move(reply);
    APPLICATION->instances()->retainForDownload(id);
    m_versionDownloads.insert(id, operation);
    ++m_pendingEdits;

    instance->updateRuntimeContext();
    auto* profile = instance->getPackProfile();
    if (!profile->reload(Net::Mode::Online, &operation->task)) {
        finishVersionDownload(id, tr("Could not reload the instance’s component profile."));
        return;
    }

    if (operation->task && !operation->task->isFinished()) {
        waitForVersionTask(operation->task.get(), id);
        return;
    }
    nextVersionDownloadStep(id);
}

void Library::waitForVersionTask(Task* task, const QString& id)
{
    // Advance only once, after the finished task has returned to the event loop.
    connect(
        task, &Task::finished, this,
        [this, id] { QMetaObject::invokeMethod(this, [this, id] { nextVersionDownloadStep(id); }, Qt::QueuedConnection); },
        Qt::SingleShotConnection);
}

void Library::nextVersionDownloadStep(const QString& id)
{
    const auto operation = m_versionDownloads.value(id);
    if (!operation) {
        return;
    }
    if (operation->cancelRequested && (!operation->task || operation->resolving || operation->task->getState() != Task::State::Failed)) {
        finishVersionDownload(id);
        return;
    }
    if (!operation->instance || !operation->lock->matches(ownedInstancePath(*operation->instance))) {
        finishVersionDownload(id, tr("The instance was removed while downloading."));
        return;
    }
    if (operation->task && !operation->task->wasSuccessful()) {
        const auto failure = operation->task->failReason();
        finishVersionDownload(id, failure.isEmpty() ? tr("Could not download the Minecraft files.") : failure);
        return;
    }
    if (operation->resolving) {
        const auto profile = operation->instance->getPackProfile()->getProfile();
        if (!profile || !profile->getMainJar() || profile->getProblemSeverity() == ProblemSeverity::Error) {
            finishVersionDownload(id, tr("Could not resolve the components needed to download Minecraft."));
            return;
        }
        operation->steps = operation->instance->createUpdateTask();
        operation->totalSteps = operation->steps.size();
        operation->resolving = false;
    }
    if (operation->steps.isEmpty()) {
        finishVersionDownload(id);
        return;
    }

    operation->task = operation->steps.takeFirst();
    waitForVersionTask(operation->task.get(), id);
    operation->task->start();
}

void Library::finishVersionDownload(const QString& id, const QString& error)
{
    const auto operation = m_versionDownloads.take(id);
    if (!operation) {
        return;
    }
    --m_pendingEdits;
    if (operation->instance && operation->lock->matches(ownedInstancePath(*operation->instance))) {
        operation->instance->saveNow();
    }
    operation->steps.clear();
    operation->task.reset();
    operation->lock.reset();
    APPLICATION->instances()->releaseAfterDownload(id);
    operation->reply({ { "cancelled", operation->cancelRequested } }, error);
}

QJsonObject Library::saveNotes(const QString& id, const QJsonObject& params, QString& error)
{
    const auto lock = lockInstance(id, error);
    if (!lock) {
        return {};
    }
    auto* instance = APPLICATION->instances()->getInstanceById(id);
    const auto value = params.value("notes");
    const auto notes = value.toString();
    const auto noteBytes = notes.toUtf8();
    if (!value.isString() || notes.contains(QChar::Null) || noteBytes.size() > g_maxNoteWriteBytes) {
        error = tr("The notes contain unsupported characters or exceed the save size limit.");
        return {};
    }
    const auto folder = ownedInstancePath(*instance);
    if (folder.isEmpty()) {
        error = tr("Could not locate the instance configuration.");
        return {};
    }
    const auto path = FS::PathCombine(folder, "instance.cfg");
    INIFile config;
    QByteArray bytes;
    auto* settings = qobject_cast<INISettingsObject*>(instance->settings());
    if (!settings || !readInstanceConfig(folder, config, bytes)) {
        error = tr("Could not read the instance configuration.");
        return {};
    }
    const auto saved = config.get("notes", QString{}).toString().toUtf8();
    if (saved.size() > g_maxNoteReadBytes) {
        error = tr("These notes are too large to edit safely.");
        return {};
    }
    if (noteRevision(saved) != params.value("revision").toString()) {
        settings->reloadFromSnapshot(config);
        error = tr("The saved notes changed outside this editor. Reopen the instance before editing them.");
        return {};
    }
    INIFile current;
    QByteArray latest;
    if (!lock->matches(folder) || !readInstanceConfig(folder, current, latest) || latest != bytes) {
        error = tr("The instance configuration changed. Reopen the instance before saving.");
        return {};
    }
    config.set("notes", notes);
    if (!config.saveFile(path)) {
        error = tr("Could not save the instance notes.");
        return {};
    }
    settings->reloadFromSnapshot(config);
    return { { "revision", noteRevision(noteBytes) } };
}

QJsonObject Library::remove(const QString& id, const QJsonObject& params, QString& error)
{
    const auto token = params.value("permanentToken");
    const auto pending = std::exchange(m_trashFailure, {});
    const auto lock = lockInstance(id, error);
    if (!lock) {
        return {};
    }
    auto* list = APPLICATION->instances();
    auto* instance = list->getInstanceById(id);
    if (!list->getLinkedInstancesById(id).isEmpty()) {
        error = tr("Other instances are linked to this instance. Remove those links first.");
        return {};
    }
    for (const auto& shortcut : instance->shortcuts()) {
        if (!ownsShortcut(*instance, shortcut)) {
            error = tr("A registered shortcut could not be verified. Remove its association before deleting this instance.");
            return {};
        }
    }

    const auto path = ownedInstancePath(*instance);
    struct stat info = {};
    if (!lock->matches(path) || !lock->identity(info)) {
        error = tr("The instance directory is no longer available.");
        return {};
    }

    const auto configHash = [&path] {
        INIFile config;
        QByteArray bytes;
        if (!readInstanceConfig(path, config, bytes)) {
            return QByteArray{};
        }
        return QCryptographicHash::hash(bytes, QCryptographicHash::Sha256);
    };
    if (!token.isUndefined()) {
        if (pending.token.isEmpty() || token.toString() != pending.token || pending.instance != id || pending.uuid != instance->uuid() ||
            pending.path != path || pending.device != info.st_dev || pending.inode != info.st_ino) {
            error = tr("The instance changed or this confirmation expired. Try moving it to the Trash again.");
            return {};
        }
        if (!QFileInfo(QFileInfo(path).absolutePath()).isWritable()) {
            m_trashFailure = pending;
            error = tr("The instance folder cannot be removed because its parent folder is not writable.");
            return {};
        }
        bool shortcutsRemoved = false;
        if (pending.configHash != configHash() || !lock->matches(path)) {
            error = tr("The instance changed or this confirmation expired. Try moving it to the Trash again.");
            return {};
        }
        if (!list->deleteInstance(id, &shortcutsRemoved)) {
            list->loadList();
            error = tr("The instance could not be fully deleted. Check the instance folder before trying again.");
            return {};
        }
        list->loadList();
        if (!shortcutsRemoved) {
            return { { "warning", tr("The instance was deleted, but some registered shortcuts could not be removed.") } };
        }
        return {};
    }

    instance->saveNow();
    if (!lock->matches(path)) {
        error = tr("The instance directory is no longer available.");
        return {};
    }
    if (list->trashInstance(id)) {
        list->loadList();
        return {};
    }
    if (ownedInstancePath(*instance) != path || !lock->matches(path)) {
        error = tr("The instance could not be moved to the system Trash.");
        return {};
    }
    const auto approval = QUuid::createUuid().toString(QUuid::WithoutBraces);
    const auto hash = configHash();
    if (hash.isEmpty()) {
        error = tr("The instance configuration could not be verified.");
        return {};
    }
    m_trashFailure = {
        .instance = id,
        .uuid = instance->uuid(),
        .path = path,
        .token = approval,
        .device = info.st_dev,
        .inode = info.st_ino,
        .configHash = hash,
    };
    return { { "permanentToken", approval } };
}

QString Library::edit(const QString& id, const QJsonObject& params, const QString& method)
{
    QString error;
    const auto lock = lockInstance(id, error);
    if (!lock) {
        return error;
    }
    auto* list = APPLICATION->instances();
    auto* instance = list->getInstanceById(id);

    if (method == "instances.memory") {
        const auto max = params.value("maxMiB");
        const auto min = params.value("minMiB");
        auto* settings = instance->settings();
        if (max.isNull() && (min.isUndefined() || min.isNull())) {
            const SettingsObject::Lock saveTogether(settings);
            settings->reset("OverrideMemory");
            settings->reset("MinMemAlloc");
            settings->reset("MaxMemAlloc");
            return {};
        }
        const auto maximum = max.toInt();
        const bool useCurrentMinimum = min.isUndefined() || min.isNull();
        const auto minimum = useCurrentMinimum ? qBound(1, settings->get("MinMemAlloc").toInt(), qMax(1, maximum)) : min.toInt();
        if (maximum <= 0 || minimum <= 0 || minimum > maximum) {
            return tr("Memory limits must be positive integers, with the minimum at or below the maximum.");
        }
        const SettingsObject::Lock saveTogether(settings);
        settings->set("OverrideMemory", true);
        settings->set("MinMemAlloc", minimum);
        settings->set("MaxMemAlloc", maximum);
        return {};
    }

    if (method == "instances.icon") {
        const auto key = params.value("icon").toString();
        if (!isBuiltInIcon(key) && !isCustomInstanceIcon(key)) {
            return tr("Choose a built-in or installed custom instance icon.");
        }
        instance->setIconKey(key);
        return {};
    }

    const auto value = params.value("group");
    if (!validLabel(value, true)) {
        return tr("Invalid group.");
    }
    list->setInstanceGroup(id, value.toString().trimmed());
    return {};
}

QJsonObject Library::rename(const QString& id, const QJsonObject& params, QString& error) const
{
    const auto label = params.value("name");
    const auto physical = params.value("renameFolder");
    if (!validLabel(label) || (!physical.isUndefined() && !physical.isBool())) {
        error = tr("Invalid instance name or folder rename option.");
        return {};
    }
    if (physical.toBool() && m_creating) {
        error = tr("Wait for the new instance to finish staging before renaming a folder.");
        return {};
    }
    const auto lock = lockInstance(id, error);
    if (!lock) {
        return {};
    }
    auto* list = APPLICATION->instances();
    auto* instance = list->getInstanceById(id);
    const auto oldName = instance->name();
    const auto name = label.toString().trimmed();
    const auto basename = FS::RemoveInvalidFilenameChars(name, '-');
    if (!physical.toBool() || oldName == name || basename == id) {
        if (oldName != name) {
            instance->setName(name);
            instance->saveNow();
        }
        return { { "id", id } };
    }

    if (!list->getLinkedInstancesById(id).isEmpty() || !instance->shortcuts().isEmpty()) {
        error = tr("Rename the display name only while this instance has shortcuts or other instances linked to it.");
        return {};
    }
    const auto folder = ownedInstancePath(*instance);
    const auto newId = FS::DirNameFromString(name, list->instanceDirs());
    const auto destination = QFileInfo(folder).absoluteDir().filePath(newId);
    if (folder.isEmpty() || newId.isEmpty() || basename == "." || basename == ".." || basename.compare(".tmp", Qt::CaseInsensitive) == 0 ||
        list->getInstanceById(newId) || QFileInfo(destination).isSymLink() || QFileInfo::exists(destination)) {
        error = tr("Choose a name that can be used for the instance folder.");
        return {};
    }

    // Save while the instance still points at the original settings path.
    const auto group = list->getInstanceGroup(id);
    instance->setName(name);
    instance->saveNow();
    if (!instance->syncInstanceDirName(destination)) {
        instance->setName(oldName);
        instance->saveNow();
        error = tr("The instance folder could not be renamed.");
        return {};
    }

    if (!group.isNull()) {
        list->setInstanceGroup(id, {});
    }
    list->loadList();
    if (!group.isNull()) {
        list->setInstanceGroup(newId, group);
    }
    return { { "id", newId } };
}

QString Library::editGroup(const QJsonObject& params, const QString& method) const
{
    if (m_creating) {
        return tr("Wait for the new instance to finish staging before editing groups.");
    }
    const auto name = params.value("name");
    if (!validLabel(name)) {
        return tr("Enter a valid group name.");
    }
    const auto group = method == "groups.icon" ? name.toString() : name.toString().trimmed();
    auto* list = APPLICATION->instances();
    const auto existing = list->getGroups();
    if (method == "groups.create") {
        if (existing.contains(group)) {
            return tr("A group with this name already exists.");
        }
        return list->setGroupIconKey(group, {}) ? QString() : tr("Could not save the new group.");
    }
    if (!existing.contains(group)) {
        return tr("Unknown group.");
    }
    if (method == "groups.remove") {
        list->deleteGroup(group);
        return {};
    }
    if (method == "groups.icon") {
        const auto icon = params.value("icon");
        const auto key = icon.toString();
        if (!icon.isString() || (!key.isEmpty() && !isBuiltInIcon(key) && !isCustomInstanceIcon(key))) {
            return tr("Choose a built-in or installed custom group icon.");
        }
        return list->setGroupIconKey(group, key) ? QString() : tr("Could not save the group icon.");
    }

    const auto newName = params.value("newName");
    if (!validLabel(newName)) {
        return tr("Enter a valid group name.");
    }
    const auto replacement = newName.toString().trimmed();
    if (replacement != group) {
        if (existing.contains(replacement)) {
            return tr("A group with this name already exists.");
        }
        list->renameGroup(group, replacement);
    }
    return {};
}

namespace {
QString parseCopyPreferences(const QJsonValue& value, InstanceCopyPrefs& preferences)
{
    if (value.isUndefined()) {
        preferences.keepPlaytime = false;
        return {};
    }
    if (!value.isObject()) {
        return QObject::tr("Copy options must be an object.");
    }

    static const QHash<QString, bool InstanceCopyPrefs::*> s_fields{
        { "copySaves", &InstanceCopyPrefs::copySaves },
        { "keepPlaytime", &InstanceCopyPrefs::keepPlaytime },
        { "copyGameOptions", &InstanceCopyPrefs::copyGameOptions },
        { "copyResourcePacks", &InstanceCopyPrefs::copyResourcePacks },
        { "copyShaderPacks", &InstanceCopyPrefs::copyShaderPacks },
        { "copyServers", &InstanceCopyPrefs::copyServers },
        { "copyMods", &InstanceCopyPrefs::copyMods },
        { "copyScreenshots", &InstanceCopyPrefs::copyScreenshots },
        { "useSymLinks", &InstanceCopyPrefs::useSymLinks },
        { "linkRecursively", &InstanceCopyPrefs::linkRecursively },
        { "useHardLinks", &InstanceCopyPrefs::useHardLinks },
        { "dontLinkSaves", &InstanceCopyPrefs::dontLinkSaves },
        { "useClone", &InstanceCopyPrefs::useClone },
    };
    const auto options = value.toObject();
    for (auto it = options.constBegin(); it != options.constEnd(); ++it) {
        const auto field = s_fields.constFind(it.key());
        if (field == s_fields.constEnd() || !it.value().isBool()) {
            return QObject::tr("Invalid copy option: %1.").arg(it.key());
        }
        preferences.*field.value() = it.value().toBool();
    }

    const bool links = preferences.useSymLinks || preferences.useHardLinks;
    if ((preferences.useSymLinks && preferences.useHardLinks) || (preferences.useClone && links)) {
        return QObject::tr("Choose only one copy mode.");
    }
    if (!links && (preferences.linkRecursively || preferences.dontLinkSaves)) {
        return QObject::tr("Choose symbolic links or hard links to use link options.");
    }
    if (preferences.dontLinkSaves && !preferences.copySaves) {
        return QObject::tr("Include saves to copy them separately.");
    }
    const bool excludesContent = !preferences.getSelectedFiltersAsRegex().isEmpty();
    if ((preferences.useHardLinks || preferences.dontLinkSaves || (preferences.useSymLinks && excludesContent)) &&
        !preferences.linkRecursively) {
        return QObject::tr("Enable recursive links to use hard links, omit content, or copy saves separately.");
    }
    return {};
}

}  // namespace

void Library::copy(const QString& id, const QJsonObject& params, Reply reply)
{
    if (m_creating) {
        reply({}, tr("Another instance is being created."));
        return;
    }
    const auto name = params.value("name").toString().trimmed();
    const auto basename = FS::RemoveInvalidFilenameChars(name, '-');
    if (!validLabel(params.value("name")) || basename == "." || basename == ".." || basename.compare(".tmp", Qt::CaseInsensitive) == 0 ||
        (params.contains("group") && !validLabel(params.value("group"), true))) {
        reply({}, tr("Choose a valid instance name and group."));
        return;
    }
    const auto icon = params.value("icon");
    if (!icon.isUndefined() && (!icon.isString() || (!isBuiltInIcon(icon.toString()) && !isCustomInstanceIcon(icon.toString())))) {
        reply({}, tr("Choose a built-in or installed custom instance icon."));
        return;
    }

    InstanceCopyPrefs preferences;
    if (const auto error = parseCopyPreferences(params.value("options"), preferences); !error.isEmpty()) {
        reply({}, error);
        return;
    }

    QString error;
    auto lock = lockInstance(id, error);
    if (!lock) {
        reply({}, error);
        return;
    }
    const auto* list = APPLICATION->instances();
    auto* original = list->getInstanceById(id);
    const auto path = ownedInstancePath(*original);
    const auto gameRoot = ownedGamePath(*original);
    if (path.isEmpty() || gameRoot.isEmpty() || containsSymlink(path)) {
        reply({}, tr("Instances containing symbolic links cannot be copied."));
        return;
    }

    const auto target = list->primaryDir();
    const QFileInfo targetRoot(target);
    const QFileInfo staging(FS::PathCombine(target, ".tmp"));
    const auto dataRoot = QDir::current().canonicalPath();
    if (dataRoot.isEmpty() || !targetRoot.canonicalFilePath().startsWith(dataRoot + "/") || !targetRoot.isDir() || targetRoot.isSymLink() ||
        staging.isSymLink() || (staging.exists() && !staging.isDir())) {
        reply({}, tr("The copy destination must be a regular directory inside the SheepLauncher library."));
        return;
    }
    const auto newId = FS::DirNameFromString(name, list->instanceDirs());
    if (newId.isEmpty() || QFileInfo(FS::PathCombine(target, newId)).isSymLink()) {
        reply({}, tr("Choose a name that can be used for the instance folder."));
        return;
    }

    const auto destination = staging.absoluteFilePath();
    if (preferences.useClone && !FS::canClone(path, destination)) {
        reply({}, tr("Reflinks are unavailable between these instance directories."));
        return;
    }
    if ((preferences.useSymLinks || preferences.useHardLinks) && !FS::canLink(path, destination)) {
        reply({}, tr("Links are unavailable between these instance directories."));
        return;
    }
    if (preferences.useHardLinks && FS::statFS(path).rootPath != FS::statFS(destination).rootPath) {
        reply({}, tr("Hard links require the source and destination to be on the same filesystem."));
        return;
    }

    original->saveNow();
    // Hold an independent snapshot for the worker if the original is removed while the copy is in flight.
    const auto source = std::make_shared<CopySource>(path, gameRoot);
    const auto group = params.contains("group") ? params.value("group").toString().trimmed() : list->getInstanceGroup(id);
    const auto iconKey = icon.toString(isCustomInstanceIcon(original->iconKey()) ? original->iconKey() : defaultInstanceIcon());
    m_creating = true;
    stage(
        new InstanceCopyTask(source.get(), preferences), name, group,
        [source, lock = std::move(lock), reply = std::move(reply)](QJsonObject result, QString error) mutable {
            if (error.isEmpty()) {
                auto* copy = APPLICATION->instances()->getInstanceById(result.value("id").toString());
                if (copy) {
                    copy->setLastLaunch(0);
                }
            }
            lock.reset();
            reply(std::move(result), std::move(error));
        },
        iconKey);
}

void Library::exportArchive(const QString& id, const QJsonObject& params, Reply reply)
{
    const auto options = InstanceExportOptions::parse(params.value("options"));
    if (!options) {
        reply({}, options.error());
        return;
    }
    QString error;
    auto lock = lockInstance(id, error);
    if (!lock) {
        reply({}, error);
        return;
    }

    auto* instance = APPLICATION->instances()->getInstanceById(id);
    const auto instancePath = ownedInstancePath(*instance);
    const auto gamePath = ownedGamePath(*instance);
    if (instancePath.isEmpty() || !lock->matches(instancePath) || gamePath.isEmpty()) {
        reply({}, tr("The instance folder is no longer available."));
        return;
    }
    instance->saveNow();
    const auto path = params.value("path").toString();
    const auto name = instance->name();
    const auto icon = isBuiltInIcon(instance->iconKey()) ? instance->iconKey() : QString("default");
    if (params.value("preview").toBool()) {
        ++m_pendingEdits;
        QtConcurrent::run([lock = std::move(lock), game = QFileInfo(gamePath).fileName(), options = *options] mutable {
            auto result = previewInstanceArchive(lock->descriptor(), game, options);
            lock.reset();
            return result;
        }).then(this, [this, reply = std::move(reply)](const Result<QJsonObject>& result) {
            --m_pendingEdits;
            if (result) {
                reply(*result, {});
            } else {
                reply({}, result.error());
            }
        });
        return;
    }
    ++m_pendingEdits;
    QtConcurrent::run([lock = std::move(lock), instancePath, game = QFileInfo(gamePath).fileName(), path, name, icon,
                       options = *options] mutable {
        auto result = exportInstanceArchive(lock->descriptor(), instancePath, game, path, name, icon, options);
        lock.reset();
        return result;
    }).then(this, [this, path, reply = std::move(reply)](const Result<>& result) {
        --m_pendingEdits;
        if (!result) {
            reply({}, result.error());
            return;
        }
        reply({ { "path", path } }, {});
    });
}

#ifdef Q_OS_MACOS
namespace {
constexpr qsizetype g_maxModrinthIndex = 16LL * 1024 * 1024;

struct LocalModrinthPack {
    QString name;
    QString version;
    QString manifestHash;
};

Result<LocalModrinthPack> readLocalModrinthPack(const QFileInfo& archive)
{
    if (!archive.isAbsolute() || !archive.isFile() || !archive.isReadable() || archive.isSymLink() ||
        archive.suffix().compare("mrpack", Qt::CaseInsensitive) != 0) {
        return std::unexpected(QObject::tr("Choose a readable local .mrpack file."));
    }
    const int fd = openFile(QFile::encodeName(archive.absoluteFilePath()).constData(), O_RDONLY | O_CLOEXEC | O_NOFOLLOW | O_NONBLOCK);
    QFile file;
    if (fd < 0) {
        return std::unexpected(QObject::tr("Could not open the selected modpack."));
    }
    if (!file.open(fd, QIODevice::ReadOnly, QFileDevice::AutoCloseHandle)) {
        ::close(fd);
        return std::unexpected(QObject::tr("Could not open the selected modpack."));
    }
    struct stat info{};
    if (::fstat(fd, &info) != 0 || !S_ISREG(info.st_mode)) {
        return std::unexpected(QObject::tr("Choose a readable local .mrpack file."));
    }
    const auto bytes = MMCZip::ArchiveReader(file.handle(), g_maxModrinthIndex).readFile("modrinth.index.json");
    if (!bytes) {
        return std::unexpected(QObject::tr("The selected archive does not contain a readable Modrinth pack index."));
    }
    const auto manifest = Json::requireObject(*bytes).and_then(ModrinthCreationTask::manifestHeader);
    if (!manifest || manifest->name.trimmed().isEmpty() || manifest->versionId.trimmed().isEmpty()) {
        return std::unexpected(QObject::tr("The selected archive has an invalid Modrinth pack index."));
    }
    return LocalModrinthPack{
        .name = manifest->name.trimmed(),
        .version = manifest->versionId,
        .manifestHash = QString::fromLatin1(QCryptographicHash::hash(*bytes, QCryptographicHash::Sha256).toHex()),
    };
}

QString installedModrinthName(const QString& path)
{
    if (path.isEmpty()) {
        return {};
    }
    const QFileInfo folder(FS::PathCombine(path, "mrpack"));
    if (!folder.isDir() || folder.isSymLink()) {
        return {};
    }
    const auto index = FS::PathCombine(folder.absoluteFilePath(), "modrinth.index.json");
    const int fd = openFile(QFile::encodeName(index).constData(), O_RDONLY | O_CLOEXEC | O_NOFOLLOW | O_NONBLOCK);
    if (fd < 0) {
        return {};
    }
    QFile file;
    if (!file.open(fd, QIODevice::ReadOnly, QFileDevice::AutoCloseHandle)) {
        ::close(fd);
        return {};
    }
    struct stat info{};
    if (::fstat(fd, &info) != 0 || !S_ISREG(info.st_mode)) {
        return {};
    }
    const auto bytes = file.read(g_maxModrinthIndex + 1);
    if (bytes.size() > g_maxModrinthIndex || file.error() != QFileDevice::NoError) {
        return {};
    }
    const auto manifest = Json::requireObject(bytes).and_then(ModrinthCreationTask::manifestHeader);
    return manifest ? manifest->name.trimmed() : QString{};
}
}  // namespace

bool Library::offerModrinthDuplicate(const QJsonObject& params, bool importPack, const Reply& reply)
{
    if (!params.value("offerDuplicateUpdate").toBool() || !params.value("interactive").toBool() ||
        APPLICATION->settings()->get("SkipModpackUpdatePrompt").toBool()) {
        return false;
    }
    const auto path = params.value("path").toString();
    const auto project = params.value("projectId").toString();
    const auto version = params.value("versionId").toString();
    std::optional<LocalModrinthPack> local;
    if (importPack) {
        if (params.value("remote").toBool() || QFileInfo(path).suffix().compare("mrpack", Qt::CaseInsensitive) != 0) {
            return false;
        }
        const auto pack = readLocalModrinthPack(QFileInfo(path));
        if (!pack) {
            // Normal import reports archive validation errors.
            return false;
        }
        local = *pack;
    } else if (params.value("provider") != "modrinth" || !validLabel(params.value("projectId")) || !validLabel(params.value("versionId"))) {
        return false;
    }
    QStringList targets;
    QJsonArray items;
    const auto* list = APPLICATION->instances();
    for (int index = 0; index < list->count(); ++index) {
        const auto* instance = list->at(index);
        if (!instance->isManagedPack() || instance->getManagedPackType() != "modrinth" || instance->uuid().isEmpty()) {
            continue;
        }
        const auto matching =
            local ? instance->getManagedPackID().isEmpty() && installedModrinthName(ownedInstancePath(*instance)) == local->name
                  : instance->getManagedPackID() == project;
        if (!matching) {
            continue;
        }
        const bool current = !local && instance->getManagedPackVersionID() == version;
        const auto folder = QFileInfo(instance->instanceRoot()).fileName();
        const auto installed = instance->getManagedPackVersionName();
        auto description = installed.isEmpty() ? folder : tr("%1 · %2").arg(installed, folder);
        if (current) {
            description += tr(" · Already installed");
        }
        targets.append(instance->uuid());
        items.append(QJsonObject{
            { "name", instance->name() },
            { "description", description },
            { "updateDisabled", current },
            { "selected", false },
        });
    }
    if (targets.isEmpty()) {
        return false;
    }
    m_creating = true;
    prompts.show(
        { { "kind", "duplicate" }, { "items", items } },
        [this, params, importPack, path, project, version, local, targets, reply](const QJsonObject& response) -> QString {
            const auto action = response.value("action").toString();
            const auto index = response.value("index").toInt(-1);
            if (action != "cancel" && action != "separate" && (action != "update" || index < 0 || index >= targets.size())) {
                return tr("Choose an existing instance or create a separate one.");
            }
            prompts.close(response.value("id").toString());
            m_creating = false;
            if (action == "cancel") {
                reply({ { "cancelled", true } }, {});
            } else if (action == "separate") {
                auto separate = params;
                separate.remove("offerDuplicateUpdate");
                create(separate, importPack, reply);
            } else {
                const auto& uuid = targets.at(index);
                const auto* instance = APPLICATION->instances()->getInstanceById(uuid);
                if (!instance || instance->uuid() != uuid || !instance->isManagedPack() || instance->getManagedPackType() != "modrinth" ||
                    instance->getManagedPackID() != project) {
                    reply({}, tr("The original Modrinth instance is no longer available."));
                    return {};
                }
                if (!local && instance->getManagedPackVersionID() == version) {
                    reply({}, tr("This version is already installed."));
                    return {};
                }
                const auto target = instance->id();
                const auto updated = [reply](QJsonObject result, const QString& error) {
                    if (error == "Aborted") {
                        reply({ { "cancelled", true } }, {});
                    } else {
                        result.insert("updated", error.isEmpty());
                        reply(result, error);
                    }
                };
                if (local) {
                    managedPack(
                        PackAction::Update,
                        { { "instanceId", target }, { "path", path }, { "manifestHash", local->manifestHash }, { "interactive", true } },
                        updated);
                } else {
                    modrinthUpdates(*instance, {}, false, this,
                                    [this, uuid, version, updated](const QJsonObject& catalog, InstanceTask*, const QString& error) {
                                        if (!error.isEmpty()) {
                                            updated({}, error);
                                            return;
                                        }
                                        const auto* current = APPLICATION->instances()->getInstanceById(uuid);
                                        if (!current || current->uuid() != uuid) {
                                            updated({}, tr("The original Modrinth instance is no longer available."));
                                            return;
                                        }
                                        for (const auto& entry : catalog.value("versions").toArray()) {
                                            const auto release = entry.toObject();
                                            if (release.value("id") == version) {
                                                const QJsonObject selection{
                                                    { "instanceId", current->id() }, { "installed", catalog.value("installed") },
                                                    { "versionId", version },        { "hash", release.value("hash") },
                                                    { "interactive", true },
                                                };
                                                managedPack(PackAction::Apply, selection, updated);
                                                return;
                                            }
                                        }
                                        updated({}, tr("That Modrinth modpack version is unavailable."));
                                    });
                }
            }
            return {};
        });
    return true;
}

void Library::managedPack(const QString& method, const QJsonObject& params, Reply reply)
{
    if (method == "instances.modpack.preview") {
        managedPack(PackAction::Preview, params, std::move(reply));
    } else if (method == "instances.modpack.update") {
        managedPack(PackAction::Update, params, std::move(reply));
    } else if (method == "instances.modpack.versions") {
        managedPack(PackAction::Versions, params, std::move(reply));
    } else if (method == "instances.modpack.apply") {
        managedPack(PackAction::Apply, params, std::move(reply));
    } else {
        reply({}, tr("Unknown managed modpack operation."));
    }
}

void Library::managedPack(PackAction action, const QJsonObject& params, Reply reply)
{
    if (m_creating) {
        reply({}, tr("Another instance operation is in progress."));
        return;
    }

    const auto id = params.value("instanceId").toString();
    QString error;
    const auto lock = lockInstance(id, error);
    if (!lock) {
        reply({}, error);
        return;
    }
    const auto* list = APPLICATION->instances();
    const auto* instance = list->getInstanceById(id);
    if (!instance->isManagedPack() || instance->getManagedPackType() != "modrinth") {
        reply({}, tr("Choose a managed Modrinth instance."));
        return;
    }
    if (const auto task = instance->getPackProfile()->getCurrentTask(); task && task->isRunning()) {
        reply({}, tr("Wait for the current instance operation to finish."));
        return;
    }

    if (action == PackAction::Versions || action == PackAction::Apply) {
        const bool apply = action == PackAction::Apply;
        if (apply) {
            m_creating = true;
        }
        const PackReply completed = [this, lock, id, apply, interactive = params.value("interactive").toBool(), reply = std::move(reply)](
                                        QJsonObject result, InstanceTask* task, QString error) {
            if (!task) {
                if (apply) {
                    m_creating = false;
                }
                reply(std::move(result), std::move(error));
                return;
            }
            const auto* target = APPLICATION->instances()->getInstanceById(id);
            const auto path = target ? ownedInstancePath(*target) : QString{};
            if (!target || target->isRunning() || !lock->matches(path) || containsSymlink(path)) {
                m_creating = false;
                task->deleteLater();
                reply({}, tr("The instance is unavailable, running or contains symbolic links."));
                return;
            }
            task->setTargetDir(QFileInfo(path).absolutePath());
            task->setConfirmUpdate(false);
            stage(
                task, target->name(), {}, [lock, reply](QJsonObject result, QString error) { reply(std::move(result), std::move(error)); },
                target->iconKey(), {}, interactive);
        };
        modrinthUpdates(*instance, params, apply, this, completed);
        return;
    }

    const QFileInfo archive(params.value("path").toString());
    const auto manifest = readLocalModrinthPack(archive);
    if (!manifest) {
        reply({}, manifest.error());
        return;
    }
    const auto path = ownedInstancePath(*instance);
    const auto installedName = installedModrinthName(path);
    const auto& packName = manifest->name;
    const auto& version = manifest->version;
    const auto& hash = manifest->manifestHash;

    // Local Modrinth archives do not include a project ID. Compare the names in the two manifests.
    if (action == PackAction::Preview) {
        reply(
            {
                { "matches", !installedName.isEmpty() && packName == installedName },
                { "version", version },
                { "manifestHash", hash },
            },
            {});
        return;
    }
    if (installedName.isEmpty() || packName != installedName) {
        reply({}, tr("The archive does not match the installed Modrinth pack."));
        return;
    }
    if (hash != params.value("manifestHash").toString()) {
        reply({}, tr("The selected pack changed. Choose it again."));
        return;
    }
    if (containsSymlink(path)) {
        reply({}, tr("Instances containing symbolic links cannot be updated."));
        return;
    }

    QMap<QString, QString> info{
        { "pack_id", instance->getManagedPackID() },
        { "original_instance_id", id },
        { "update_manifest_sha256", hash },
    };
    auto* task = new InstanceImportTask(QUrl::fromLocalFile(archive.absoluteFilePath()), false, nullptr, std::move(info));
    task->setTargetDir(QFileInfo(path).absolutePath());
    task->setConfirmUpdate(false);
    const auto icon = instance->iconKey();
    m_creating = true;
    stage(
        task, instance->name(), {},
        [lock, reply = std::move(reply)](QJsonObject result, QString error) { reply(std::move(result), std::move(error)); }, icon, {},
        params.value("interactive").toBool());
}
#endif

namespace {
constexpr qsizetype g_maxLogoBytes = 8LL * 1024 * 1024;

bool validLogoUrl(const QUrl& url)
{
    return url.isValid() && url.scheme() == "https" && url.userInfo().isEmpty() && url.port(443) == 443 && !url.path().isEmpty();
}

class PackLogoSink final : public Net::MetaCacheSink {
   public:
    PackLogoSink(const MetaEntryPtr& entry, QString host)
        : MetaCacheSink(entry, new Net::ChecksumValidator(QCryptographicHash::Md5)), m_host(std::move(host))
    {}

    InitResult init(QNetworkRequest& request) override
    {
        // Prism reinitializes the sink on each redirect.
        if (!validLogoUrl(request.url()) || request.url().host() != m_host) {
            return std::unexpected("Unexpected modpack artwork redirect.");
        }
        request.setAttribute(QNetworkRequest::RedirectPolicyAttribute, QNetworkRequest::ManualRedirectPolicy);
        m_remaining = g_maxLogoBytes;
        return MetaCacheSink::init(request);
    }

    Result<> write(const QByteArray& data) override
    {
        if (data.size() > m_remaining) {
            return std::unexpected("Modpack artwork exceeds the download limit.");
        }
        m_remaining -= data.size();
        return MetaCacheSink::write(data);
    }

   private:
    QString m_host;
    qsizetype m_remaining = 0;
};

QString packLogoBase(const QString& provider, const QUrl& url)
{
    if (!validLogoUrl(url)) {
        return {};
    }
    const auto host = url.host();
    if (provider == "modrinth" && host == BuildConfig.MODRINTH_DOWNLOAD_HOST) {
        return "ModrinthModpacks";
    }
    if (provider == "atlauncher" && host == QUrl(BuildConfig.ATL_DOWNLOAD_SERVER_URL).host()) {
        return "ATLauncherPacks";
    }
    if (provider == "ftb" && host == "cdn.feed-the-beast.com") {
        return "FTBPacks";
    }
    if (provider == "technic" && host == "cdn.technicpack.net") {
        return "TechnicPacks";
    }
    return {};
}

void requestPack(const QJsonObject& params, QObject* context, PackReply reply)
{
    const auto provider = params.value("provider").toString();
    if (provider == "modrinth") {
        modrinthCatalog(params, context, std::move(reply));
        return;
    }
    if (provider == "atlauncher") {
        atlCatalog(params, context, reply);
        return;
    }
    if (provider == "ftb") {
        ftbCatalog(params, context, std::move(reply));
        return;
    }
    if (provider == "technic") {
        technicCatalog(params, context, reply);
        return;
    }
    reply({}, nullptr,
          provider == "curseforge" || provider == "flame" ? QObject::tr("CurseForge is not available in Sheep Launcher yet.")
                                                          : QObject::tr("Unknown modpack source."));
}

}  // namespace

void Library::packs(const QJsonObject& params, const Reply& reply)
{
    const auto offset = params.value("offset");
    const auto query = params.value("query");
    if (params.contains("versionId") || (params.contains("projectId") && !validLabel(params.value("projectId"))) ||
        (!offset.isUndefined() && (offset.toInt(-1) < 0 || offset.toInt() > MaxPackOffset)) ||
        (!query.isUndefined() && (!query.isString() || query.toString().size() > 256))) {
        reply({}, tr("Invalid modpack search or project."));
        return;
    }
    const auto provider = params.value("provider").toString();
    requestPack(params, this, [this, provider, reply](QJsonObject result, InstanceTask* task, QString error) {
        if (task) {
            task->deleteLater();
            reply({}, QObject::tr("Unexpected modpack installation request."));
            return;
        }
        // Keep remote URLs inside the backend. Only recently advertised artwork can be requested.
        auto projects = result.value("projects").toArray();
        for (qsizetype i = 0; i < projects.size(); ++i) {
            auto project = projects.at(i).toObject();
            const auto raw = project.take("logoUrl").toString();
            const auto url = raw.size() <= 4096 ? QUrl(raw, QUrl::StrictMode) : QUrl{};
            const auto base = packLogoBase(provider, url);
            if (!base.isEmpty()) {
                const auto key = QString::fromLatin1(QCryptographicHash::hash(url.toEncoded(), QCryptographicHash::Sha256).toHex());
                m_packLogos.insert(key, new PackLogo{ .base = base, .url = url });
                project.insert("logoKey", key);
            }
            projects[i] = project;
        }
        if (!projects.isEmpty()) {
            result.insert("projects", projects);
        }
        reply(std::move(result), std::move(error));
    });
}

void Library::packLogo(const QString& key, const Reply& reply)
{
    const auto* logo = m_packLogos.object(key);
    const auto pending = m_packLogoReplies.find(key);
    if (pending != m_packLogoReplies.end() && pending->size() < 16) {
        pending->append(reply);
        return;
    }
    if (!logo || pending != m_packLogoReplies.end() || m_packLogoReplies.size() >= 32) {
        reply({ { "path", QString{} } }, {});
        return;
    }
    m_packLogoReplies.insert(key, { reply });

    const auto entry = APPLICATION->metacache()->resolveEntry(logo->base, "logos/" + key);
    auto* job = new NetJob("Modpack artwork", APPLICATION->network());
    job->setParent(this);
    job->setAskRetry(false);
    const auto request = Net::Request::makeCustomRequest({ .url = logo->url });
    request->setSink(std::make_unique<PackLogoSink>(entry, logo->url.host()));
    job->addNetAction(request);
    connect(job, &NetJob::finished, this, [this, key, job, path = entry->getFullPath()] {
        job->deleteLater();
        const QFileInfo file(path);
        const bool available =
            job->wasSuccessful() && file.isFile() && !file.isSymLink() && file.size() > 0 && file.size() <= g_maxLogoBytes;
        const QJsonObject result{ { "path", available ? path : QString{} } };
        const auto callbacks = m_packLogoReplies.take(key);
        for (const auto& callback : callbacks) {
            callback(result, {});
        }
    });
    job->start();
}

namespace {
bool isCreationIcon(const QString& key)
{
    return key == "default" || isBuiltInIcon(key) || isCustomInstanceIcon(key);
}

}  // namespace

QString Library::templateRevision()
{
    const auto configured = APPLICATION->settings()->get("TemplateDir").toString();
    const QFileInfo folder(configured);
    const auto path = folder.canonicalFilePath();
    struct stat info = {};
    if (configured.isEmpty() || folder.isSymLink() || !folder.isDir() || !folder.isReadable() || path.isEmpty() ||
        ::lstat(QFile::encodeName(path).constData(), &info) != 0 || !S_ISDIR(info.st_mode)) {
        return {};
    }
    const auto prefix = path.endsWith('/') ? path : path + '/';
    for (const auto& root : APPLICATION->instances()->instanceDirs()) {
        const auto directory = QFileInfo(root).canonicalFilePath();
        const QFileInfo staging(QDir(directory).filePath(".tmp"));
        const auto temp = staging.canonicalFilePath();
        if (directory.isEmpty() || directory == path || directory.startsWith(prefix) || staging.isSymLink() ||
            (!temp.isEmpty() && (temp == path || temp.startsWith(prefix) || path.startsWith(temp + '/')))) {
            return {};
        }
    }
    const auto identity = path.toUtf8() + ':' + QByteArray::number(static_cast<qulonglong>(info.st_dev)) + ':' +
                          QByteArray::number(static_cast<qulonglong>(info.st_ino));
    return QString::fromLatin1(QCryptographicHash::hash(identity, QCryptographicHash::Sha256).toHex());
}

namespace {
bool safeTemplateTree(const QString& path, bool destination)
{
    const QFileInfo root(path);
    if (root.isSymLink() || !root.isDir()) {
        return false;
    }
    QDirIterator entries(path, QDir::AllEntries | QDir::Hidden | QDir::System | QDir::NoDotAndDotDot, QDirIterator::Subdirectories);
    while (entries.hasNext()) {
        const auto file = entries.nextFileInfo();
        struct stat info = {};
        if (file.isSymLink() || ::lstat(QFile::encodeName(file.filePath()).constData(), &info) != 0 ||
            (!S_ISDIR(info.st_mode) && (!S_ISREG(info.st_mode) || (destination && info.st_nlink != 1)))) {
            return false;
        }
    }
    return true;
}

bool usableCreationRoot(const QString& path)
{
    const auto data = QDir::current().canonicalPath();
    const QFileInfo root(path);
    const QFileInfo staging(FS::PathCombine(path, ".tmp"));
    return !data.isEmpty() && path.startsWith(data + '/') && root.isDir() && root.isWritable() && root.canonicalFilePath() == path &&
           !staging.isSymLink() && (!staging.exists() || (staging.isDir() && staging.isWritable()));
}

QString installFtbAppIcon(const QByteArray& png)
{
    const QTemporaryDir staging;
    if (!staging.isValid()) {
        return {};
    }
    const auto key = "ftb-app-" + QUuid::createUuid().toString(QUuid::Id128);
    QFile file(QDir(staging.path()).filePath(key + ".png"));
    if (!file.open(QIODevice::WriteOnly | QIODevice::NewOnly) || file.write(png) != png.size() || !file.flush()) {
        return {};
    }
    file.close();
    QString error;
    const auto result = instanceIcons("instances.icons.import", { { "paths", QJsonArray{ file.fileName() } } }, error);
    return error.isEmpty() ? result.value("firstImported").toString() : QString{};
}

}  // namespace

QJsonObject Library::creationRoots()
{
    QJsonArray roots;
    const auto* list = APPLICATION->instances();
    for (const auto& root : list->instanceDirs()) {
        if (usableCreationRoot(root)) {
            roots.append(QJsonObject{ { "path", root }, { "primary", root == list->primaryDir() } });
        }
    }
    return {
        { "roots", roots },
        { "lastUsed", APPLICATION->settings()->get("LastUsedInstDirForNewInstance").toString() },
    };
}

void Library::ftbAppList(const QJsonObject& params, const Reply& reply)
{
    auto* settings = APPLICATION->settings();
    const auto requested = params.value("directory");
    auto directory = settings->get("FTBAppInstancesPath").toString();
    if (!requested.isUndefined()) {
        directory = ftbAppDirectory(requested.toString());
        if (directory.isEmpty()) {
            reply({}, tr("Choose a readable FTB App instances folder."));
            return;
        }
        settings->set("FTBAppInstancesPath", directory);
    }
    QtConcurrent::run(listFtbAppInstances, QDir::homePath(), directory).then(this, [reply](const QJsonObject& result) {
        reply(result, {});
    });
}

void Library::createPack(const QJsonObject& params,
                         const QString& name,
                         const QString& group,
                         const QString& icon,
                         const QString& templateId,
                         const QString& root,
                         const Reply& reply)
{
    if (!validLabel(params.value("projectId")) || !validLabel(params.value("versionId"))) {
        reply({}, tr("Choose a modpack and a version."));
        return;
    }
    m_creating = true;
    requestPack(params, this,
                [this, name, group, icon, templateId, root, reply, interactive = params.value("interactive").toBool()](
                    const QJsonObject&, InstanceTask* task, const QString& error) {
                    if (!task || !error.isEmpty()) {
                        m_creating = false;
                        if (task) {
                            task->deleteLater();
                        }
                        reply({}, error.isEmpty() ? tr("Could not prepare the selected modpack.") : error);
                        return;
                    }
                    if (!isCreationIcon(icon)) {
                        m_creating = false;
                        task->deleteLater();
                        reply({}, tr("Choose a built-in or installed custom instance icon."));
                        return;
                    }
                    task->setCopyTemplateDir(!templateId.isEmpty());
                    task->setProperty("templateId", templateId);
                    stage(task, name, group, reply, icon, root, interactive);
                });
}

QJsonObject Library::archiveOperation(const QString& operationId, bool cancel)
{
    auto* task = m_archiveImport.data();
    const bool active = task != nullptr && !operationId.isEmpty() && operationId == m_archiveOperationId && task->isRunning();
    const bool canCancel = active && task->canAbort();
    if (cancel) {
        return { { "cancelled", canCancel && task->abort() } };
    }
    return {
        { "active", active },
        { "canCancel", canCancel },
        { "current", active ? task->getProgress() : 0 },
        { "total", active ? task->getTotalProgress() : 0 },
    };
}

void Library::create(const QJsonObject& params, bool importPack, const Reply& reply)
{
    if (m_creating) {
        reply({}, tr("Another instance is being created."));
        return;
    }
    const auto archivePath = QFileInfo(params.value("path").toString());
    const auto ftbAppPath = params.value("ftbAppPath");
    auto nameOption = params.value("name");
    if (importPack && nameOption.isUndefined()) {
        nameOption = archivePath.completeBaseName();
    }
    const auto name = nameOption.toString().trimmed();
    const auto group = params.value("group").toString().trimmed();
    if (!validLabel(nameOption) || name == "." || name == ".." || (params.contains("group") && !validLabel(params.value("group"), true))) {
        reply({}, tr("Choose a valid instance name and group."));
        return;
    }

    const auto requestedIcon = params.value("icon");
    const auto icon = requestedIcon.toString("default");
    if (!requestedIcon.isUndefined() && (!requestedIcon.isString() || !isCreationIcon(icon))) {
        reply({}, tr("Choose a built-in or installed custom instance icon."));
        return;
    }

    const auto rootOption = params.value("creationRoot");
    const auto root = rootOption.toString();
    if (!rootOption.isUndefined() &&
        (!rootOption.isString() || !APPLICATION->instances()->instanceDirs().contains(root) || !usableCreationRoot(root))) {
        reply({}, tr("The selected instance folder is no longer available."));
        return;
    }

    const auto templateOption = params.value("useTemplate");
    if (!templateOption.isUndefined() && !templateOption.isBool()) {
        reply({}, tr("Choose whether to use the instance template."));
        return;
    }
    const bool useTemplate = templateOption.toBool();
    const auto templateId = useTemplate ? params.value("templateId").toString() : QString{};
    if (useTemplate && (templateId.isEmpty() || templateId != templateRevision())) {
        reply({}, tr("The configured instance template is unavailable."));
        return;
    }

    if (!ftbAppPath.isUndefined()) {
        if (!importPack || params.contains("provider") || params.contains("path") || params.contains("remote") ||
            params.contains("allowBundledMods") || useTemplate) {
            reply({}, tr("Choose an FTB App instance as the import source."));
            return;
        }
        const auto source = ftbAppDirectory(ftbAppPath.toString());
        const auto destination = root.isEmpty() ? APPLICATION->instances()->primaryDir() : root;
        if (source.isEmpty()) {
            reply({}, tr("The selected FTB App instance folder is no longer available."));
            return;
        }
        if (!usableCreationRoot(destination) || !canStageFtbAppImport(source, destination)) {
            reply({}, tr("Choose an available instance destination outside the FTB App source folder."));
            return;
        }
        m_creating = true;
        auto* task = new LocalFtbAppImport(source);
        stage(
            task, name, group,
            [task, icon, reply](QJsonObject result, QString error) {
                if (error.isEmpty() && icon == "default" && !task->iconPng().isEmpty()) {
                    auto* instance = APPLICATION->instances()->getInstanceById(result.value("id").toString());
                    const auto imported = instance ? installFtbAppIcon(task->iconPng()) : QString{};
                    if (instance && !imported.isEmpty()) {
                        instance->setIconKey(imported);
                        instance->saveNow();
                    } else {
                        auto warning = result.value("warning").toString();
                        if (!warning.isEmpty()) {
                            warning += '\n';
                        }
                        warning +=
                            tr("The FTB App instance was imported with the default grass icon because its artwork could not be saved.");
                        result.insert("warning", warning);
                    }
                }
                reply(std::move(result), std::move(error));
            },
            icon == "default" ? defaultInstanceIcon() : icon, root);
        return;
    }

    if (params.contains("provider")) {
        if (importPack || params.contains("version") || params.contains("loader") || params.contains("loaderVersion")) {
            reply({}, tr("Choose either a modpack or a custom instance."));
            return;
        }
#ifdef Q_OS_MACOS
        if (offerModrinthDuplicate(params, false, reply)) {
            return;
        }
#endif
        createPack(params, name, group, icon, templateId, root, reply);
        return;
    }
    if (importPack) {
        const auto remote = params.value("remote");
        const auto allowBundledMods = params.value("allowBundledMods");
        const auto operationId = params.value("operationId").toString();
        static const QRegularExpression s_operation(QStringLiteral(R"(\A[a-zA-Z0-9_-]{1,64}\z)"));
        if (params.contains("operationId") && !s_operation.match(operationId).hasMatch()) {
            reply({}, tr("Invalid archive operation ID."));
            return;
        }
        if ((!remote.isUndefined() && !remote.isBool()) || (!allowBundledMods.isUndefined() && !allowBundledMods.isBool())) {
            reply({}, tr("Invalid instance archive source."));
            return;
        }
        if (remote.toBool() && allowBundledMods.toBool()) {
            reply({}, tr("Bundled mods can only be approved for a locally selected archive."));
            return;
        }
        const auto extension = archivePath.suffix().toLower();
        const auto consent = params.value("packwizConsent").toString();
        const auto archiveHash = params.value("archiveSha256").toString();
        if (params.contains("packwizConsent") || params.contains("archiveSha256")) {
            static const QRegularExpression s_digest(QStringLiteral(R"(\A[0-9a-f]{64}\z)"));
            if (remote.toBool() || extension != "zip" || allowBundledMods.toBool() || useTemplate ||
                (consent != "trust" && consent != "skip") || !s_digest.match(archiveHash).hasMatch()) {
                reply({}, tr("Packwiz setup requires a reviewed local instance ZIP."));
                return;
            }
        }
        if (!archivePath.isAbsolute() || !archivePath.isFile() || !archivePath.isReadable() || archivePath.isSymLink() ||
            (extension != "mrpack" && extension != "zip")) {
            reply({}, tr("Choose a readable local .mrpack or instance .zip file."));
            return;
        }
        if (!usableCreationRoot(root.isEmpty() ? APPLICATION->instances()->primaryDir() : root)) {
            reply({}, tr("The selected instance folder is no longer available."));
            return;
        }
#ifdef Q_OS_MACOS
        if (offerModrinthDuplicate(params, true, reply)) {
            return;
        }
#endif
        m_creating = true;
        auto* task = new LocalInstanceImport(
            archivePath.absoluteFilePath(),
            {
                .modrinth = extension == "mrpack",
                .remote = remote.toBool(),
                .allowBundledMods = allowBundledMods.isBool() ? std::optional(allowBundledMods.toBool()) : std::nullopt,
                .packwizConsent = consent,
                .archiveSha256 = archiveHash,
            });
        task->setCopyTemplateDir(!templateId.isEmpty());
        task->setProperty("templateId", templateId);
        m_archiveOperationId = operationId;
        m_archiveImport = task;
        stage(
            task, name, group,
            [this, task, reply](const QJsonObject& result, const QString& error) {
                m_archiveImport.clear();
                m_archiveOperationId.clear();
                if (task->getState() == Task::State::AbortedByUser) {
                    reply({ { "cancelled", true } }, {});
                } else {
                    reply(result, error);
                }
            },
            icon == "default" ? defaultInstanceIcon() : icon, root, params.value("interactive").toBool());
        return;
    }

    const auto version = params.value("version").toString();
    if (version.isEmpty()) {
        reply({}, tr("Choose a Minecraft version."));
        return;
    }
    m_creating = true;
    catalog.versions([this, version, name, group, icon, params, templateId, root, reply](const QJsonObject&, const QString& error) {
        const auto list = APPLICATION->metadataIndex()->get("net.minecraft");
        if (!error.isEmpty() || !list->hasVersion(version)) {
            m_creating = false;
            reply({}, error.isEmpty() ? tr("Unknown Minecraft version.") : error);
            return;
        }
        if (!isCreationIcon(icon)) {
            m_creating = false;
            reply({}, tr("Choose a built-in or installed custom instance icon."));
            return;
        }
        VanillaCreationTask* task = nullptr;
        if (params.contains("loader") || params.contains("loaderVersion")) {
            const auto uid = params.value("loader").toString();
            const auto loader = selectedLoaderVersion(uid, params.value("loaderVersion").toString(), version);
            if (!loader) {
                m_creating = false;
                reply({}, tr("Choose a compatible mod loader version from the catalog."));
                return;
            }
            task = new VanillaCreationTask(list->getVersion(version), uid, loader);
        } else {
            task = new VanillaCreationTask(list->getVersion(version));
        }
        task->setCopyTemplateDir(!templateId.isEmpty());
        task->setProperty("templateId", templateId);
        stage(task, name, group, reply, icon == "default" ? defaultInstanceIcon() : icon, root);
    });
}

void Library::stage(InstanceTask* task,
                    const QString& name,
                    const QString& group,
                    const Reply& reply,
                    const QString& icon,
                    const QString& creationRoot,
                    bool interactive)
{
    auto* list = APPLICATION->instances();
    if (!creationRoot.isEmpty()) {
        if (!list->instanceDirs().contains(creationRoot) || !usableCreationRoot(creationRoot)) {
            m_creating = false;
            task->deleteLater();
            reply({}, tr("The selected instance folder is no longer available."));
            return;
        }
        task->setTargetDir(creationRoot);
    }
    const auto templateId = task->property("templateId").toString();
    if (task->shouldCopyTemplateDir() && (templateId.isEmpty() || templateId != templateRevision())) {
        m_creating = false;
        task->deleteLater();
        reply({}, tr("The configured instance template is unavailable."));
        return;
    }
    if (task->shouldCopyTemplateDir()) {
        task->validateTemplate = [templateId](const QString& staging) {
            const auto source = QFileInfo(APPLICATION->settings()->get("TemplateDir").toString()).canonicalFilePath();
            const auto destination = QFileInfo(staging).canonicalFilePath();
            return templateId == templateRevision() && !destination.isEmpty() && !destination.startsWith(source + '/') &&
                   !QFileInfo(staging).isSymLink() && safeTemplateTree(source, false) && safeTemplateTree(destination, true);
        };
    }
    if (interactive) {
        prompts.attach(task);
        enableAtlPrompt(task, prompts);
    }
    task->setName(name);
    task->setIcon(icon);
    auto* staging = list->wrapInstanceTask(task);
    staging->setParent(this);
    // Prism generates a unique directory ID at commit, including for identical names.
    connect(list, &InstanceList::instanceSelectRequest, staging, [staging](const QString& id) { staging->setProperty("createdId", id); });
    connect(staging, &Task::finished, this, [this, staging, group, creationRoot, reply] {
        m_creating = false;
        staging->deleteLater();
        const auto id = staging->property("createdId").toString();
        if (!staging->wasSuccessful()) {
            reply({}, staging->failReason());
            return;
        }
        if (id.isEmpty()) {
            reply({}, tr("Sheep did not return an instance ID."));
            return;
        }
        // A first commit can trigger lazy loading of the existing group file.
        // Assign the group after that reload, once the new ID is registered.
        if (!group.isEmpty()) {
            APPLICATION->instances()->setInstanceGroup(id, group);
        }
        if (!creationRoot.isEmpty()) {
            APPLICATION->settings()->set("LastUsedInstDirForNewInstance", creationRoot);
        }
        QJsonObject result{ { "id", id } };
        if (!staging->warnings().isEmpty()) {
            result.insert("warning", staging->warnings().join('\n'));
        }
        reply(result, {});
    });
    staging->start();
}

}  // namespace Sheep

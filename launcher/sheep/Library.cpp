// SPDX-License-Identifier: GPL-3.0-only

#include "Library.h"

#include <QCryptographicHash>
#include <QDirIterator>
#include <QFile>
#include <QFileInfo>
#include <QJsonArray>
#include <QRegularExpression>
#include <QPointer>
#include <fcntl.h>
#include <sys/file.h>
#include <sys/stat.h>
#include <unistd.h>
#include "Application.h"
#include "FileSystem.h"
#include "InstanceCopyTask.h"
#include "InstanceContent.h"
#include "InstanceDownloads.h"
#include "InstanceSettings.h"
#include "InstanceVersions.h"
#include "PackCatalog.h"
#include "InstanceImportTask.h"
#include "InstanceList.h"
#include "Json.h"
#include "NullInstance.h"
#include "archive/ArchiveReader.h"
#include "icons/IconList.h"
#include "meta/Index.h"
#include "meta/VersionList.h"
#include "minecraft/ModLoaderType.h"
#include "minecraft/PackProfile.h"
#include "minecraft/VanillaInstanceCreationTask.h"
#include "modplatform/modrinth/ModrinthInstanceCreationTask.h"
#include "settings/INISettingsObject.h"

namespace Sheep {

class InstanceLock {
   public:
    explicit InstanceLock(const QString& path)
        : descriptor(::open(QFile::encodeName(path).constData(), O_RDONLY | O_DIRECTORY | O_CLOEXEC | O_NOFOLLOW))
    {
        if (descriptor != -1 && ::flock(descriptor, LOCK_EX | LOCK_NB) == -1) {
            ::close(descriptor);
            descriptor = -1;
        }
    }

    ~InstanceLock()
    {
        if (descriptor != -1) {
            ::close(descriptor);
        }
    }

    bool acquired() const { return descriptor != -1; }

   private:
    Q_DISABLE_COPY(InstanceLock)
    int descriptor;
};

namespace {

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
    const auto path = folder.canonicalFilePath();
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
    if (!path.isAbsolute() || path.isSymLink() || instance.uuid().isEmpty())
        return false;
#ifdef Q_OS_MACOS
    if (!path.isDir() || path.suffix() != "app")
        return false;
    const QFileInfo script(QDir(path.filePath()).filePath("Contents/MacOS/Run.command"));
    if (script.canonicalFilePath() != path.canonicalFilePath() + "/Contents/MacOS/Run.command")
        return false;
    const auto arguments = FS::quoteShortcutArgs({"--launch", instance.uuid()});
#else
    if (path.suffix() != "desktop")
        return false;
    const auto script = path;
    const auto arguments = QString("--launch %1").arg(instance.uuid());
#endif
    QFile file(script.filePath());
    return script.isFile() && script.size() <= 64 * 1024 && file.open(QIODevice::ReadOnly) &&
           file.read(64 * 1024).contains(arguments.toUtf8());
}

constexpr qsizetype maxDetailEntries = 128;
constexpr qsizetype maxNoteBytes = 64 * 1024;
constexpr qsizetype maxLogBytes = 256 * 1024;
constexpr int readDirectoryFlags = O_RDONLY | O_DIRECTORY | O_CLOEXEC | O_NOFOLLOW;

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
    const int game = ::open(QFile::encodeName(gamePath).constData(), readDirectoryFlags);
    if (game == -1) {
        return {};
    }
    const int logs = ::openat(game, "logs", readDirectoryFlags);
    ::close(game);
    if (logs == -1) {
        return {};
    }
    const int file = ::openat(logs, "latest.log", O_RDONLY | O_NOFOLLOW | O_CLOEXEC | O_NONBLOCK);
    ::close(logs);
    if (file == -1) {
        return {};
    }

    struct stat info {};
    QByteArray output;
    if (::fstat(file, &info) == 0 && S_ISREG(info.st_mode) && info.st_nlink == 1) {
        const auto offset = qMax<off_t>(0, info.st_size - maxLogBytes);
        output.resize(maxLogBytes);
        const auto readSize = ::pread(file, output.data(), maxLogBytes, offset);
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

}

std::shared_ptr<InstanceLock> Library::lockInstance(const QString& id, QString& error) const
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

QJsonArray Library::instances() const
{
    QJsonArray result;
    auto list = APPLICATION->instances();
    for (int i = 0; i < list->count(); ++i) {
        auto instance = list->at(i);
        auto profile = instance->getPackProfile();
        auto* settings = instance->settings();
        const auto memoryOverride = settings->get("OverrideMemory").toBool();
        const auto memoryValue = [settings, memoryOverride](const QString& key) {
            return memoryOverride ? QJsonValue(settings->get(key).toInt()) : QJsonValue(QJsonValue::Null);
        };
        QString lockError;
        const bool locked = !lockInstance(instance->id(), lockError);
        // Reading the stored version loads the local component index without resolving downloads.
        const auto version = profile->storedComponentVersion("net.minecraft");
        const auto installed = profile->getModLoaders();
        QJsonArray loaders;
        for (const auto loader : ModLoaderType::all()) {
            if (installed.contains(loader))
                loaders.append(loader.toString());
        }
        result.append(QJsonObject{
            { "id", instance->id() }, { "name", instance->name() },
            { "path", QDir(instance->instanceRoot()).absolutePath() }, { "gameRoot", ownedGamePath(*instance) },
            { "group", list->getInstanceGroup(instance->id()) },
            { "lastLaunch", qMax<qint64>(0, instance->lastLaunch()) },
            { "version", version }, { "icon", instance->iconKey() },
            { "loaders", loaders },
            { "packPlatform", instance->isManagedPack() ? instance->getManagedPackType() : QString() },
            { "packId", instance->isManagedPack() ? instance->getManagedPackID() : QString() },
            { "showGameTime", settings->get("ShowGameTime").toBool() },
            { "countGameTime", settings->get("CountGameTime").toBool() },
            { "playtimeSeconds", qMax<qint64>(0, instance->totalTimePlayed()) },
            { "lastPlaytimeSeconds", qMax<qint64>(0, instance->lastTimePlayed()) },
            { "maxMiB", memoryValue("MaxMemAlloc") }, { "minMiB", memoryValue("MinMemAlloc") },
            { "overrideConsole", settings->get("OverrideConsole").toBool() },
            { "showConsole", settings->get("ShowConsole").toBool() },
            { "showConsoleOnError", settings->get("ShowConsoleOnError").toBool() },
            { "autoCloseConsole", settings->get("AutoCloseConsole").toBool() },
            { "locked", locked }, { "running", instance->isRunning() },
        });
    }
    return result;
}

static bool validLabel(const QJsonValue& value, bool allowEmpty = false)
{
    const auto text = value.toString().trimmed();
    static const QRegularExpression controls(QStringLiteral("[\\x00-\\x1f]"));
    return value.isString() && (allowEmpty || !text.isEmpty()) && text.size() <= 128 && !text.contains(controls);
}

QJsonArray Library::groups() const
{
    return QJsonArray::fromStringList(APPLICATION->instances()->getGroups());
}

QJsonObject Library::details(const QString& id, QString& error) const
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
            mods.append(QJsonObject{{"name", name}, {"enabled", enabled}});
            if (mods.size() == maxDetailEntries)
                break;
        }
    }

    QJsonArray worlds;
    for (const auto& entry : contentEntries(gamePath, "saves", QDir::Dirs)) {
        const QFileInfo level(FS::PathCombine(entry.absoluteFilePath(), "level.dat"));
        if (level.isFile() && !level.isSymLink()) {
            worlds.append(entry.fileName());
            if (worlds.size() == maxDetailEntries)
                break;
        }
    }

    QJsonArray screenshots;
    for (const auto& entry : contentEntries(gamePath, "screenshots", QDir::Files)) {
        const auto extension = entry.suffix().toLower();
        if (extension == "png" || extension == "jpg" || extension == "jpeg" || extension == "gif" || extension == "webp") {
            screenshots.append(entry.fileName());
            if (screenshots.size() == maxDetailEntries)
                break;
        }
    }

    return {
        {"notes", QString::fromUtf8(instance->notes().toUtf8().left(maxNoteBytes))},
        {"mods", mods},
        {"worlds", worlds},
        {"screenshots", screenshots},
        {"latestLog", latestLog(gamePath)},
    };
}

void Library::editor(const QString& method, const QJsonObject& params, Reply reply)
{
    const auto id = params.value("instanceId").toString();
    auto* instance = APPLICATION->instances()->getInstanceById(id);
    if (!instance || instance->id() != id || ownedGamePath(*instance).isEmpty())
        return reply({}, tr("Unknown instance or unsafe game directory."));

    if (method == "java.test")
        return testInstanceJava(instance, params, this, std::move(reply));

    const bool write = method.endsWith(".update");
    const bool settings = method.startsWith("instances.settings");
    if (params.contains(settings ? "changes" : "action") != write ||
        (write && (settings ? !params.value("changes").isObject() : params.value("action").toString().isEmpty())))
        return reply({}, tr("Invalid instance editor request."));

    if (method == "instances.versions.catalog")
        return loadInstanceVersionCatalog(instance, params, std::move(reply));

    QString error;
    std::shared_ptr<InstanceLock> lock;
    if (write) {
        lock = lockInstance(id, error);
        if (!lock)
            return reply({}, error);
    }
    if (method.startsWith("instances.downloads")) {
        // Network requests outlive this dispatch. Retain the exclusive instance
        // lock through publication, then release it before the client refreshes.
        ++pendingEdits;
        return instanceDownloads(instance, params, this,
                                 [this, reply = std::move(reply), lock = std::move(lock)](QJsonObject result, QString failure) mutable {
                                     --pendingEdits;
                                     lock.reset();
                                     reply(result, failure);
                                 });
    }
    QJsonObject result;
    if (settings)
        result = instanceSettings(instance, params, error);
    else if (method.startsWith("instances.content"))
        result = instanceContent(instance, params, error);
    else {
        result = instanceVersions(instance, params, error);
        // Prism resolves the new component graph asynchronously. Retain the
        // same writer lock as launch and downloads until it is safe to refresh.
        if (error.isEmpty() && write && params.value("action") == "set") {
            const auto task = instance->getPackProfile()->getCurrentTask();
            if (task && !task->isFinished()) {
                ++pendingEdits;
                connect(task.get(), &Task::finished, this,
                        [this, task, guard = QPointer<MinecraftInstance>(instance), lock = std::move(lock),
                         reply = std::move(reply)]() mutable {
                            --pendingEdits;
                            if (!guard)
                                return reply({}, tr("The instance was removed while resolving versions."));
                            guard->saveNow();
                            QString error;
                            auto snapshot = instanceVersions(guard, {}, error);
                            if (!task->wasSuccessful())
                                snapshot.insert("warning", tr("Version saved. Prism could not resolve its dependencies. %1").arg(task->failReason()));
                            lock.reset();
                            reply(snapshot, error);
                        }, Qt::SingleShotConnection);
                return;
            }
        }
    }
    reply(result, error);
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
    if (method == "instances.remove") {
        if (!list->getLinkedInstancesById(id).isEmpty()) {
            return tr("Other instances are linked to this instance. Remove those links first.");
        }
        for (const auto& shortcut : instance->shortcuts()) {
            if (!ownsShortcut(*instance, shortcut))
                return tr("A registered shortcut could not be verified. Remove its association before deleting this instance.");
        }
        instance->saveNow();
        if (ownedInstancePath(*instance).isEmpty() || !list->trashInstance(id)) {
            return tr("The instance could not be moved to the system Trash.");
        }
        list->loadList();
        return {};
    }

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

    if (method == "instances.notes") {
        const auto value = params.value("notes");
        const auto notes = value.toString();
        if (instance->notes().toUtf8().size() > maxNoteBytes) {
            return tr("The existing notes exceed 64 KiB. Editing this preview would discard text.");
        }
        if (!value.isString() || notes.contains(QChar::Null) || notes.toUtf8().size() > maxNoteBytes) {
            return tr("Notes must be text of at most 64 KiB.");
        }
        instance->setNotes(notes);
        return {};
    }

    if (method == "instances.icon") {
        const auto key = params.value("icon").toString();
        const auto* icon = APPLICATION->icons()->icon(key);
        // The pane library also ships these legacy MultiMC icons.
        const bool legacyIcon = key == "ftb_glow" || key == "infinity";
        if ((!icon || !icon->has(IconType::Builtin)) && !legacyIcon) {
            return tr("Choose a built-in instance icon.");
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

QJsonObject Library::rename(const QString& id, const QJsonObject& params, QString& error)
{
    const auto label = params.value("name");
    const auto physical = params.value("renameFolder");
    if (!validLabel(label) || (!physical.isUndefined() && !physical.isBool())) {
        error = tr("Invalid instance name or folder rename option.");
        return {};
    }
    if (physical.toBool() && creating) {
        error = tr("Wait for the new instance to finish staging before renaming a folder.");
        return {};
    }
    const auto lock = lockInstance(id, error);
    if (!lock)
        return {};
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
    if (folder.isEmpty() || newId.isEmpty() || basename == "." || basename == ".." ||
        basename.compare(".tmp", Qt::CaseInsensitive) == 0 || list->getInstanceById(newId) ||
        QFileInfo(destination).isSymLink() || QFileInfo::exists(destination)) {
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

    if (!group.isNull())
        list->setInstanceGroup(id, {});
    list->loadList();
    if (!group.isNull())
        list->setInstanceGroup(newId, group);
    return { { "id", newId } };
}

QString Library::editGroup(const QJsonObject& params, const QString& method)
{
    if (creating) {
        return tr("Wait for the new instance to finish staging before editing groups.");
    }
    const auto name = params.value("name");
    if (!validLabel(name)) {
        return tr("Enter a valid group name.");
    }
    const auto group = name.toString().trimmed();
    auto* list = APPLICATION->instances();
    const auto existing = list->getGroups();
    if (method == "groups.create") {
        if (existing.contains(group)) {
            return tr("A group with this name already exists.");
        }
        list->setGroupIconKey(group, {});
        return {};
    }
    if (!existing.contains(group)) {
        return tr("Unknown group.");
    }
    if (method == "groups.remove") {
        list->deleteGroup(group);
        return {};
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

void Library::copy(const QString& id, const QJsonObject& params, Reply reply)
{
    if (creating) {
        return reply({}, tr("Another instance is being created."));
    }
    const auto name = params.value("name").toString().trimmed();
    if (!validLabel(params.value("name")) || name == "." || name == ".." ||
        (params.contains("group") && !validLabel(params.value("group"), true))) {
        return reply({}, tr("Choose a valid instance name and group."));
    }
    QString error;
    const auto lock = lockInstance(id, error);
    if (!lock) {
        return reply({}, error);
    }
    auto* list = APPLICATION->instances();
    auto* original = list->getInstanceById(id);
    const auto path = ownedInstancePath(*original);
    if (path.isEmpty() || containsSymlink(path)) {
        return reply({}, tr("Instances containing symbolic links cannot be copied."));
    }
    original->saveNow();
    // Hold an independent snapshot for the worker even if an external process
    // removes the original from the library while the copy is in flight.
    auto source = std::make_shared<NullInstance>(
        APPLICATION->settings(), std::make_unique<INISettingsObject>(FS::PathCombine(path, "instance.cfg")), path);
    const auto group = params.contains("group") ? params.value("group").toString().trimmed() : list->getInstanceGroup(id);
    InstanceCopyPrefs preferences;
    preferences.keepPlaytime = false;
    creating = true;
    stage(new InstanceCopyTask(source.get(), preferences), name, group, [source, lock, reply = std::move(reply)](QJsonObject result, QString error) {
        if (error.isEmpty()) {
            auto* copy = APPLICATION->instances()->getInstanceById(result.value("id").toString());
            if (copy) {
                copy->setLastLaunch(0);
            }
        }
        reply(std::move(result), std::move(error));
    }, original->iconKey());
}

void Library::managedPack(const QString& method, const QJsonObject& params, Reply reply)
{
#if !defined(Q_OS_MACOS)
    return reply({}, tr("Managed modpack updates are unavailable on this platform."));
#else
    if (creating)
        return reply({}, tr("Another instance operation is in progress."));

    const QFileInfo archive(params.value("path").toString());
    if (!archive.isAbsolute() || !archive.isFile() || !archive.isReadable() || archive.suffix().compare("mrpack", Qt::CaseInsensitive) != 0)
        return reply({}, tr("Choose a readable local .mrpack file."));

    const auto id = params.value("instanceId").toString();
    QString error;
    const auto lock = lockInstance(id, error);
    if (!lock)
        return reply({}, error);
    auto* list = APPLICATION->instances();
    auto* instance = list->getInstanceById(id);
    if (!instance->isManagedPack() || instance->getManagedPackType() != "modrinth")
        return reply({}, tr("Choose a managed Modrinth instance."));
    if (auto task = instance->getPackProfile()->getCurrentTask(); task && task->isRunning())
        return reply({}, tr("Wait for the current instance operation to finish."));

    const auto bytes = MMCZip::ArchiveReader(archive.absoluteFilePath()).readFile("modrinth.index.json");
    if (!bytes)
        return reply({}, tr("The selected archive does not contain a Modrinth pack index."));
    const auto manifest = Json::requireObject(*bytes).and_then(ModrinthCreationTask::manifestHeader);
    if (!manifest || manifest->name.trimmed().isEmpty() || manifest->versionId.trimmed().isEmpty())
        return reply({}, tr("The selected archive has an invalid Modrinth pack index."));
    const auto packName = manifest->name.trimmed();
    const auto version = manifest->versionId;

    const auto path = ownedInstancePath(*instance);
    const QFileInfo oldIndexFolder(FS::PathCombine(path, "mrpack"));
    QString installedName;
    if (oldIndexFolder.isDir() && !oldIndexFolder.isSymLink() && !containsSymlink(oldIndexFolder.absoluteFilePath())) {
        const auto oldIndex = FS::PathCombine(oldIndexFolder.absoluteFilePath(), "modrinth.index.json");
        if (auto installed = Json::requireObject(oldIndex).and_then(ModrinthCreationTask::manifestHeader))
            installedName = installed->name.trimmed();
    }
    const auto hash = QString::fromLatin1(QCryptographicHash::hash(*bytes, QCryptographicHash::Sha256).toHex());

    // Local Modrinth archives do not include a project ID. Compare the names in the two manifests.
    if (method == "instances.modpack.preview") {
        return reply({ { "matches", !installedName.isEmpty() && packName == installedName },
                       { "version", version },
                       { "manifestHash", hash },
                       { "skipConfirmation", APPLICATION->settings()->get("SkipModpackUpdatePrompt").toBool() } }, {});
    }
    if (installedName.isEmpty() || packName != installedName)
        return reply({}, tr("The archive does not match the installed Modrinth pack."));
    if (hash != params.value("manifestHash").toString())
        return reply({}, tr("The selected pack changed. Choose it again."));
    if (containsSymlink(path))
        return reply({}, tr("Instances containing symbolic links cannot be updated."));

    QMap<QString, QString> info{ { "pack_id", instance->getManagedPackID() },
                                 { "original_instance_id", id },
                                 { "update_manifest_sha256", hash } };
    auto* task = new InstanceImportTask(QUrl::fromLocalFile(archive.absoluteFilePath()), false, nullptr, std::move(info));
    task->setTargetDir(QFileInfo(path).absolutePath());
    task->setConfirmUpdate(false);
    const auto icon = instance->iconKey();
    creating = true;
    stage(task, instance->name(), {}, [lock, reply = std::move(reply)](QJsonObject result, QString error) {
        reply(std::move(result), std::move(error));
    }, icon);
#endif
}

static void requestPack(const QJsonObject& params, QObject* context, PackReply reply)
{
    const auto provider = params.value("provider").toString();
    if (provider == "modrinth")
        return modrinthCatalog(params, context, std::move(reply));
    if (provider == "atlauncher")
        return atlCatalog(params, context, std::move(reply));
    if (provider == "ftb")
        return ftbCatalog(params, context, std::move(reply));
    if (provider == "technic")
        return technicCatalog(params, context, std::move(reply));
    reply({}, nullptr, provider == "curseforge" || provider == "flame"
                           ? QObject::tr("CurseForge is not available in Sheep Launcher yet.")
                           : QObject::tr("Unknown modpack source."));
}

void Library::packs(const QJsonObject& params, Reply reply)
{
    const auto offset = params.value("offset");
    const auto query = params.value("query");
    if (params.contains("versionId") || (params.contains("projectId") && !validLabel(params.value("projectId"))) ||
        (!offset.isUndefined() && (offset.toInt(-1) < 0 || offset.toInt() > 10000)) ||
        (!query.isUndefined() && (!query.isString() || query.toString().size() > 256)))
        return reply({}, tr("Invalid modpack search or project."));
    requestPack(params, this, [reply](QJsonObject result, InstanceTask* task, QString error) {
        if (task) {
            task->deleteLater();
            return reply({}, QObject::tr("Unexpected modpack installation request."));
        }
        reply(result, error);
    });
}

void Library::createPack(const QJsonObject& params, const QString& name, const QString& group, Reply reply)
{
    if (!validLabel(params.value("projectId")) || !validLabel(params.value("versionId")))
        return reply({}, tr("Choose a modpack and a version."));
    creating = true;
    requestPack(params, this, [this, name, group, reply](QJsonObject, InstanceTask* task, QString error) {
        if (!task || !error.isEmpty()) {
            creating = false;
            if (task)
                task->deleteLater();
            return reply({}, error.isEmpty() ? tr("Could not prepare the selected modpack.") : error);
        }
        stage(task, name, group, reply);
    });
}

void Library::create(const QJsonObject& params, bool importPack, Reply reply)
{
    if (creating)
        return reply({}, tr("Another instance is being created."));
    const auto name = params.value("name").toString().trimmed();
    const auto group = params.value("group").toString().trimmed();
    if (!validLabel(params.value("name")) || name == "." || name == ".." ||
        (params.contains("group") && !validLabel(params.value("group"), true)))
        return reply({}, tr("Choose a valid instance name and group."));

    if (params.contains("provider")) {
        if (importPack || params.contains("version") || params.contains("loader") || params.contains("loaderVersion"))
            return reply({}, tr("Choose either a modpack or a custom instance."));
        return createPack(params, name, group, std::move(reply));
    }
    if (importPack) {
        const QFileInfo archive(params.value("path").toString());
        if (!archive.isAbsolute() || !archive.isFile() || !archive.isReadable() || archive.suffix().toLower() != "mrpack")
            return reply({}, tr("Choose a readable local .mrpack file."));
        creating = true;
        stage(new InstanceImportTask(QUrl::fromLocalFile(archive.absoluteFilePath()), false), name, group, std::move(reply));
        return;
    }

    const auto version = params.value("version").toString();
    if (version.isEmpty())
        return reply({}, tr("Choose a Minecraft version."));
    creating = true;
    catalog.versions([this, version, name, group, params, reply](QJsonObject, QString error) {
        const auto list = APPLICATION->metadataIndex()->get("net.minecraft");
        if (!error.isEmpty() || !list->hasVersion(version)) {
            creating = false;
            return reply({}, error.isEmpty() ? tr("Unknown Minecraft version.") : error);
        }
        if (params.contains("loader") || params.contains("loaderVersion")) {
            const auto uid = params.value("loader").toString();
            const auto loader = selectedLoaderVersion(uid, params.value("loaderVersion").toString(), version);
            if (!loader) {
                creating = false;
                return reply({}, tr("Choose a compatible mod loader version from the catalog."));
            }
            return stage(new VanillaCreationTask(list->getVersion(version), uid, loader), name, group, reply);
        }
        stage(new VanillaCreationTask(list->getVersion(version)), name, group, reply);
    });
}

void Library::stage(InstanceTask* task, const QString& name, const QString& group, Reply reply, const QString& icon)
{
    task->setName(name);
    task->setIcon(icon);
    auto* list = APPLICATION->instances();
    auto* staging = list->wrapInstanceTask(task);
    staging->setParent(this);
    // Prism generates a unique directory ID at commit, including for identical names.
    connect(list, &InstanceList::instanceSelectRequest, staging, [staging](const QString& id) {
        staging->setProperty("createdId", id);
    });
    connect(staging, &Task::finished, this, [this, staging, group, reply] {
        creating = false;
        staging->deleteLater();
        const auto id = staging->property("createdId").toString();
        if (!staging->wasSuccessful())
            return reply({}, staging->failReason());
        if (id.isEmpty())
            return reply({}, tr("Prism did not return an instance ID."));
        // A first commit can trigger lazy loading of the existing group file.
        // Assign the group after that reload, once the new ID is registered.
        if (!group.isEmpty())
            APPLICATION->instances()->setInstanceGroup(id, group);
        QJsonObject result{ { "id", id } };
        if (!staging->warnings().isEmpty())
            result.insert("warning", staging->warnings().join('\n'));
        reply(result, {});
    });
    staging->start();
}

}  // namespace Sheep

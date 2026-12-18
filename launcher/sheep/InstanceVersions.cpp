// SPDX-License-Identifier: GPL-3.0-only
#include "InstanceVersions.h"

#include <archive.h>
#include <archive_entry.h>
#include <QCryptographicHash>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QJsonArray>
#include <QJsonDocument>
#include <QPointer>
#include <QRegularExpression>
#include <QTemporaryFile>
#include <QUrl>
#include <algorithm>

#include "Application.h"
#include "FileSystem.h"
#include "Version.h"
#include "meta/Index.h"
#include "minecraft/Component.h"
#include "minecraft/MinecraftInstance.h"
#include "minecraft/ModLoaderType.h"
#include "minecraft/OneSixVersionFormat.h"
#include "minecraft/PackProfile.h"

namespace Sheep {
namespace {

constexpr QLatin1StringView g_minecraft("net.minecraft");

bool safeUid(const QString& uid)
{
    static const QRegularExpression s_syntax(QStringLiteral(R"(\A[A-Za-z0-9][A-Za-z0-9_.-]{0,159}\z)"));
    return !uid.contains("..") && s_syntax.match(uid).hasMatch();
}

std::optional<ModLoaderType> loaderFor(const QString& uid)
{
    for (const auto loader : ModLoaderType::all()) {
        if (auto component = loader.componentId(); component && *component == uid) {
            return loader;
        }
    }
    return {};
}

bool hasCatalog(PackProfile* profile, const QString& uid)
{
    if (!safeUid(uid)) {
        return false;
    }
    if (uid == g_minecraft || loaderFor(uid)) {
        return true;
    }
    return profile->getComponent(uid) && APPLICATION->metadataIndex()->hasUid(uid);
}

bool canChooseVersion(PackProfile* profile, const QString& uid)
{
    return hasCatalog(profile, uid) || ((uid == "org.lwjgl" || uid == "org.lwjgl3") && profile->getComponent(uid));
}

bool supportsMinecraft(const Meta::Version::Ptr& version, const QString& baseVersion)
{
    const auto required = version->requiredVersion(g_minecraft);
    return required.isEmpty() || required == baseVersion;
}

bool loaderSupported(const QString& uid, const QString& version)
{
    if (const auto loader = loaderFor(uid)) {
        const auto oldest = loader->minGameVersion();
        if (oldest && Version(version) < *oldest) {
            return false;
        }
    }
    return true;
}

constexpr qint64 g_maxPatchBytes = 4LL * 1024 * 1024;

constexpr qint64 g_maxLocalJarBytes = 512LL * 1024 * 1024;

bool safeDestinationDirectory(const QString& directory)
{
    const QFileInfo info(directory);
    return !info.isSymLink() && (!info.exists() || info.isDir());
}

bool validNewComponent(const MinecraftInstance* instance, PackProfile* profile, const QString& uid, QString& error)
{
    const auto normalized = uid.toLower();
    if (!safeUid(uid) || normalized == g_minecraft || loaderFor(normalized) || APPLICATION->metadataIndex()->hasUid(uid) ||
        APPLICATION->metadataIndex()->hasUid(normalized)) {
        error = QObject::tr("Choose an identifier that is not reserved for a built-in component.");
        return false;
    }
    const QFileInfo patchRoot(QDir(instance->instanceRoot()).filePath("patches"));
    const QFileInfo patch(profile->patchFilePathForUid(uid));
    bool exists = false;
    for (int row = 0; row < profile->rowCount() && !exists; ++row) {
        exists = profile->getComponent(row)->getID().compare(uid, Qt::CaseInsensitive) == 0;
    }
    if (!safeDestinationDirectory(patchRoot.absoluteFilePath()) || exists || patch.exists() || patch.isSymLink()) {
        error = QObject::tr("The component identifier already exists or its patch directory is unavailable.");
        return false;
    }
    return true;
}

QFileInfo localInput(const QJsonObject& params, const QString& extension, qint64 maximum)
{
    const auto path = params.value("path").toString();
    QFileInfo info;
    info.setFile(path);
    if (path.contains(QChar::Null) || !info.isAbsolute() || !info.isFile() || info.isSymLink() || !info.isReadable() || info.size() <= 0 ||
        info.size() > maximum || info.suffix().compare(extension, Qt::CaseInsensitive) != 0) {
        return {};
    }
    return info;
}

bool safeRelativePath(const QString& path)
{
    if (path.isEmpty()) {
        return true;
    }
    if (QDir::isAbsolutePath(path) || path.contains(QChar::Null) || path.contains('\\') || path.contains(':')) {
        return false;
    }
    return std::ranges::all_of(path.split('/'), [](const QString& part) { return !part.isEmpty() && part != "." && part != ".."; });
}

bool validReferences(const QJsonValue& value, int depth = 0)
{
    if (depth > 64) {
        return false;
    }
    if (value.isArray()) {
        const auto entries = value.toArray();
        return std::ranges::all_of(entries, [depth](const auto& entry) { return validReferences(entry, depth + 1); });
    }
    if (!value.isObject()) {
        return true;
    }
    const auto object = value.toObject();
    for (auto item = object.begin(); item != object.end(); ++item) {
        if (item.key() == "path" || item.key() == "MMC-filename") {
            if (!item.value().isString() || !safeRelativePath(item.value().toString())) {
                return false;
            }
        } else if (item.key() == "url" || item.key() == "MMC-absoluteUrl" || item.key() == "MMC-absulute_url") {
            const QUrl url(item.value().toString());
            if (!item.value().isString() || (!url.isEmpty() && (!url.isValid() || url.scheme() != "https" || url.host().isEmpty()))) {
                return false;
            }
        } else if (!validReferences(item.value(), depth + 1)) {
            return false;
        }
    }
    return true;
}

bool validLibraryPaths(const VersionFilePtr& file)
{
    const auto valid = [](const LibraryPtr& library) {
        if (!library) {
            return false;
        }
        const auto& coordinates = library->rawName();
        return coordinates.valid() && safeRelativePath(coordinates.toPath());
    };
    const auto validList = [&valid](const auto& libraries) { return std::all_of(libraries.begin(), libraries.end(), valid); };
    return validList(file->libraries) && validList(file->mavenFiles) && validList(file->jarMods) && validList(file->mods) &&
           (!file->mainJar || valid(file->mainJar)) &&
           std::all_of(file->agents.begin(), file->agents.end(), [&valid](const auto& agent) { return valid(agent.library); });
}

bool importComponent(const MinecraftInstance* instance, PackProfile* profile, const QJsonObject& params, QString& error)
{
    const auto source = localInput(params, "json", g_maxPatchBytes);
    QFile input(source.absoluteFilePath());
    if (!source.isFile() || !input.open(QIODevice::ReadOnly)) {
        error = QObject::tr("Choose a readable local component JSON file of at most 4 MiB.");
        return false;
    }
    const auto bytes = input.read(g_maxPatchBytes + 1);
    const auto document = QJsonDocument::fromJson(bytes);
    if (bytes.size() > g_maxPatchBytes || !document.isObject() || !validReferences(document.object())) {
        error = QObject::tr("The component JSON is invalid or uses unsupported file paths or URLs.");
        return false;
    }
    const auto component = OneSixVersionFormat::versionFileFromJson(document, source.fileName(), false);
    if (!component || (*component)->getProblemSeverity() == ProblemSeverity::Error || !validLibraryPaths(*component)) {
        error = QObject::tr("Sheep could not validate this component.");
        return false;
    }
    if (!validNewComponent(instance, profile, (*component)->uid, error)) {
        return false;
    }
    // Import exactly the bytes we validated, even if the selected file changes.
    QTemporaryFile staged(QDir(instance->instanceRoot()).filePath(".sheep-component-XXXXXX"));
    if (!staged.open() || staged.write(bytes) != bytes.size() || !staged.flush()) {
        error = QObject::tr("Could not stage the component for import.");
        return false;
    }
    staged.close();
    if (!profile->installComponents({ staged.fileName() })) {
        error = QObject::tr("Sheep could not import the component.");
        return false;
    }
    return true;
}

bool validJar(const QFileInfo& source, bool agent)
{
    // A seekable ZIP reader checks the directory without unpacking classes.
    const auto archive = std::unique_ptr<struct archive, decltype(&archive_read_free)>(archive_read_new(), &archive_read_free);
    if (!archive || !source.isFile()) {
        return false;
    }
    archive_read_support_format_zip_seekable(archive.get());
    const auto path = source.absoluteFilePath().toStdWString();
    if (archive_read_open_filename_w(archive.get(), path.c_str(), 10240) != ARCHIVE_OK) {
        return false;
    }
    archive_entry* entry = nullptr;
    for (int i = 0; i < 4096 && archive_read_next_header(archive.get(), &entry) == ARCHIVE_OK; ++i) {
        if (archive_entry_filetype(entry) != AE_IFREG) {
            continue;
        }
        if (!agent) {
            return true;
        }
        const auto name = QString::fromUtf8(archive_entry_pathname(entry));
        if (name.compare("META-INF/MANIFEST.MF", Qt::CaseInsensitive) != 0) {
            continue;
        }
        constexpr qsizetype maxManifest = 65536;
        const auto length = archive_entry_size(entry);
        if (length <= 0 || length > maxManifest) {
            return false;
        }
        QByteArray data(length, Qt::Uninitialized);
        qsizetype used = 0;
        while (used < data.size()) {
            const auto read = archive_read_data(archive.get(), &data[used], data.size() - used);
            if (read <= 0) {
                return false;
            }
            used += read;
        }
        return std::ranges::any_of(data.split('\n'), [](const QByteArray& line) {
            return line.toLower().startsWith("premain-class:") && !line.mid(14).trimmed().isEmpty();
        });
    }
    return false;
}

bool installLocalJar(const MinecraftInstance* instance,
                     PackProfile* profile,
                     const QString& action,
                     const QJsonObject& params,
                     QString& error)
{
    const bool agent = action == "add-agent";
    const auto source = localInput(params, "jar", g_maxLocalJarBytes);
    if (!validJar(source, agent)) {
        error = agent ? QObject::tr("Choose a readable JAR with an agent Premain-Class manifest entry.")
                      : QObject::tr("Choose a readable local Java archive of at most 512 MiB.");
        return false;
    }
    const auto payloadDir = action == "add-jar-mod" ? instance->jarModsDir() : instance->getLocalLibraryPath();
    if (!safeDestinationDirectory(QDir(instance->instanceRoot()).filePath("patches")) || !safeDestinationDirectory(payloadDir)) {
        error = QObject::tr("The component or local library folder is unavailable.");
        return false;
    }
    if (action == "replace-jar") {
        const QFileInfo patch(profile->patchFilePathForUid("customjar"));
        const QFileInfo payload(QDir(payloadDir).filePath("customjar-1.jar"));
        if (profile->getComponent("customjar") || patch.exists() || patch.isSymLink() || payload.isSymLink() ||
            (payload.exists() && (!payload.isFile() || payload.canonicalFilePath() == source.canonicalFilePath()))) {
            error = QObject::tr("Remove the existing Minecraft JAR replacement before adding another.");
            return false;
        }
    }
    const auto before = profile->rowCount();
    if (action == "add-jar-mod") {
        profile->installJarMods({ source.absoluteFilePath() });
    } else if (agent) {
        profile->installAgents({ source.absoluteFilePath() });
    } else {
        profile->installCustomJar(source.absoluteFilePath());
    }
    if (profile->rowCount() != before + 1) {
        error = QObject::tr("Sheep could not install the selected JAR.");
        return false;
    }
    return true;
}

QFileInfo overrideFile(const MinecraftInstance* instance, const ComponentPtr& component)
{
    if (!safeUid(component->getID())) {
        return {};
    }
    QFileInfo file;
    file.setFile(component->getFilename());
    const QFileInfo patchRoot(QDir(instance->instanceRoot()).filePath("patches"));
    if (patchRoot.isSymLink() || file.isSymLink() || (patchRoot.exists() && !patchRoot.isDir()) || (file.exists() && !file.isFile())) {
        return {};
    }
    return file;
}

QFileInfo cachedVersionFile(const ComponentPtr& component)
{
    const auto& version = component->requestedVersion();
    if (!safeUid(component->getID()) || version.isEmpty() || version.contains('/') || version.contains('\\') ||
        version.contains(QChar::Null)) {
        return {};
    }
    const QDir cache(QDir::current().filePath("meta"));
    const QFileInfo package(cache.filePath(component->getID()));
    if (QFileInfo(cache.absolutePath()).isSymLink() || package.isSymLink()) {
        return {};
    }
    QFileInfo file;
    file.setFile(QDir(package.absoluteFilePath()).filePath(version + ".json"));
    if (!file.isFile() || file.isSymLink() || file.size() > g_maxPatchBytes) {
        return {};
    }
    return file;
}

QJsonDocument readComponentDocument(const QFileInfo& source)
{
    QFile file(source.absoluteFilePath());
    if (!source.isFile() || source.size() > g_maxPatchBytes || !file.open(QIODevice::ReadOnly)) {
        return {};
    }
    const auto bytes = file.read(g_maxPatchBytes + 1);
    return bytes.size() <= g_maxPatchBytes ? QJsonDocument::fromJson(bytes) : QJsonDocument();
}

bool loadCachedComponent(const ComponentPtr& component)
{
    if (component->isCustomizable()) {
        return true;
    }
    const auto document = readComponentDocument(cachedVersionFile(component));
    return document.isObject() && component->loadLocalVersionData(document.object());
}

QJsonArray componentProblems(const ComponentPtr& component, const QFileInfo& override)
{
    QList<PatchProblem> problems;
    if (component->getVersionFile()) {
        problems = component->getProblems();
    } else {
        const auto source = override.isFile() ? override : cachedVersionFile(component);
        if (source.filePath().isEmpty()) {
            problems = component->getProblems();
        } else {
            const auto document = readComponentDocument(source);
            if (document.isObject()) {
                const auto payload =
                    OneSixVersionFormat::versionFileFromJson(document, source.fileName(), document.object().contains("order"));
                if (payload) {
                    problems = (*payload)->getProblems();
                } else {
                    problems.append(
                        { .m_severity = ProblemSeverity::Error, .m_description = QObject::tr("Could not read component metadata.") });
                }
            } else {
                problems.append(
                    { .m_severity = ProblemSeverity::Error, .m_description = QObject::tr("Could not read component metadata.") });
            }
        }
    }
    QJsonArray result;
    for (const auto& problem : problems) {
        if (problem.m_severity != ProblemSeverity::None) {
            result.append(QJsonObject{
                { "severity", problem.m_severity == ProblemSeverity::Error ? "error" : "warning" },
                { "description", problem.m_description },
            });
        }
    }
    return result;
}

QJsonObject snapshot(const MinecraftInstance* instance, PackProfile* profile)
{
    QJsonArray components;
    for (int row = 0; row < profile->rowCount(); ++row) {
        const auto component = profile->getComponent(row);
        const auto uid = component->getID();
        const auto loader = loaderFor(uid);
        auto name = component->getName();
        if (name == uid) {
            if (uid == g_minecraft) {
                name = QObject::tr("Minecraft");
            } else if (loader) {
                name = loader->displayName();
            }
        }
        const auto file = overrideFile(instance, component);
        const bool managed = !file.filePath().isEmpty();
        const bool custom = component->isCustom() || file.isFile();
        const bool official = hasCatalog(profile, uid);
        QJsonObject record{
            { "uid", uid },
            { "name", name },
            { "version", profile->storedComponentVersion(uid) },
            { "enabled", component->isEnabled() },
            { "custom", custom },
            { "changeable", managed && !custom && canChooseVersion(profile, uid) },
            { "removable", managed && component->isRemovable() },
            { "toggleable", managed && component->canBeDisabled() },
            { "customizable", managed && !custom && (component->isCustomizable() || cachedVersionFile(component).isFile()) },
            { "revertible", managed && custom && official && file.size() <= g_maxPatchBytes },
            { "moveUp", managed && row > 0 && component->isMoveable() && profile->getComponent(row - 1)->isMoveable() },
            {
                "moveDown",
                managed && row + 1 < profile->rowCount() && component->isMoveable() && profile->getComponent(row + 1)->isMoveable(),
            },
            { "problems", componentProblems(component, file) },
        };
        if (custom && file.isFile()) {
            record.insert("overridePath", file.absoluteFilePath());
        }
        components.append(record);
    }

    QJsonArray loaders;
    const auto base = profile->storedComponentVersion(g_minecraft);
    for (const auto loader : ModLoaderType::all()) {
        if (const auto uid = loader.componentId(); uid && (profile->getComponent(*uid) || loaderSupported(*uid, base))) {
            loaders.append(QJsonObject{ { "uid", *uid }, { "name", loader.displayName() } });
        }
    }
    QJsonObject result{ { "components", components }, { "loaders", loaders } };
    if (instance->isManagedPack()) {
        const auto platform = instance->getManagedPackType();
        const auto id = instance->getManagedPackID();
        QJsonObject pack{
            { "type", platform },
            { "name", instance->getManagedPackName() },
            { "version", instance->getManagedPackVersionName() },
        };
        static const QRegularExpression s_modrinthId(QStringLiteral(R"(\A[A-Za-z0-9_-]{1,128}\z)"));
        static const QRegularExpression s_curseForgeId(QStringLiteral(R"(\A[1-9][0-9]{0,15}\z)"));
        if (platform == "modrinth" && s_modrinthId.match(id).hasMatch()) {
            pack.insert("homepage", "https://modrinth.com/modpack/" + id);
        } else if (platform == "flame" && s_curseForgeId.match(id).hasMatch()) {
            pack.insert("homepage", "https://www.curseforge.com/projects/" + id);
        }
        result.insert("pack", pack);
    }
    return result;
}

QJsonObject catalogResult(const Meta::VersionList::Ptr& list, const QString& baseVersion)
{
    auto versions = list->versions();
    std::ranges::stable_sort(versions, [](const auto& lhs, const auto& rhs) { return lhs->rawTime() > rhs->rawTime(); });
    QJsonArray choices;
    for (const auto& version : versions) {
        if (version->version().isEmpty() || !supportsMinecraft(version, baseVersion)) {
            continue;
        }
        choices.append(QJsonObject{
            { "version", version->version() },
            { "type", version->type() },
            { "releaseTime", version->rawTime() != 0 ? version->time().toUTC().toString(Qt::ISODate) : QString{} },
            { "recommended", version->isRecommended() },
        });
    }
    return { { "choices", choices } };
}

Meta::Version::Ptr versionToSet(PackProfile* profile, const QString& uid, const QString& version, QString& error)
{
    const auto base = profile->storedComponentVersion(g_minecraft);
    if (!hasCatalog(profile, uid) || version.isEmpty() || version.size() > 256 || !loaderSupported(uid, base)) {
        error = QObject::tr("Choose a supported component and version.");
        return {};
    }
    const auto versions = APPLICATION->metadataIndex()->get(uid);
    if (!versions->hasVersion(version)) {
        error = QObject::tr("Load the component's version catalog before choosing a version.");
        return {};
    }
    auto selected = versions->getVersion(version);
    if (!supportsMinecraft(selected, base)) {
        error = QObject::tr("This version is incompatible with Minecraft %1.").arg(base);
        return {};
    }
    return selected;
}

QList<ComponentPtr> enabledConflicts(PackProfile* profile, const Meta::Version& selected)
{
    QList<ComponentPtr> conflicts;
    for (const auto& conflict : selected.conflictsSet()) {
        if (const auto component = profile->getComponent(conflict.uid); component && component->isEnabled()) {
            conflicts.append(component);
        }
    }
    return conflicts;
}

bool stockConflict(const MinecraftInstance* instance, const ComponentPtr& component)
{
    const auto file = overrideFile(instance, component);
    return !component->isCustom() && !file.filePath().isEmpty() && !file.exists();
}

QJsonObject previewLoaderInstall(const MinecraftInstance* instance,
                                 PackProfile* profile,
                                 const QString& uid,
                                 const QString& version,
                                 QString& error)
{
    if (!loaderFor(uid) || profile->getComponent(uid)) {
        error = QObject::tr("Choose a loader that is not installed on this instance.");
        return {};
    }
    const auto selected = versionToSet(profile, uid, version, error);
    if (!selected) {
        return {};
    }
    QJsonArray conflicts;
    for (const auto& component : enabledConflicts(profile, *selected)) {
        if (!stockConflict(instance, component)) {
            error = QObject::tr("Disable or remove %1 before installing this version.").arg(component->getName());
            return {};
        }
        conflicts.append(QJsonObject{
            { "uid", component->getID() },
            { "name", component->getName() },
            { "version", profile->storedComponentVersion(component->getID()) },
            { "canDisable", component->canBeDisabled() },
            { "canUninstall", component->isRemovable() },
        });
    }
    return { { "conflicts", conflicts } };
}

bool setVersion(const MinecraftInstance* instance, PackProfile* profile, const QString& uid, const QJsonObject& params, QString& error)
{
    const auto version = params.value("version").toString();
    const auto selected = versionToSet(profile, uid, version, error);
    if (!selected) {
        return false;
    }
    const auto base = profile->storedComponentVersion(g_minecraft);
    const auto conflicts = enabledConflicts(profile, *selected);
    const auto component = profile->getComponent(uid);
    if (params.contains("resolutions")) {
        const auto plan = params.value("resolutions").toObject();
        if (!loaderFor(uid) || component || !params.value("resolutions").isObject() || plan.size() != conflicts.size()) {
            error = QObject::tr("The loader conflicts changed. Go back and review the installation again.");
            return false;
        }
        QStringList disable;
        QStringList uninstall;
        for (const auto& conflict : conflicts) {
            const auto conflictUid = conflict->getID();
            const auto decision = plan.value(conflictUid).toObject();
            const auto action = decision.value("action").toString();
            if (!stockConflict(instance, conflict) ||
                decision.value("version").toString() != profile->storedComponentVersion(conflictUid)) {
                error = QObject::tr("The loader conflicts changed. Go back and review the installation again.");
                return false;
            }
            if (action == "disable" && conflict->canBeDisabled()) {
                {
                    disable.append(conflictUid);
                }
            } else if (action == "uninstall" && conflict->isRemovable()) {
                {
                    uninstall.append(conflictUid);
                }
            } else if (action != "keep") {
                error = QObject::tr("Choose an action available for each conflicting component.");
                return false;
            }
        }
        if (!profile->installLoaderVersion(*selected, disable, uninstall)) {
            error = QObject::tr("Sheep could not install the loader.");
            return false;
        }
        return true;
    }
    if (!conflicts.isEmpty()) {
        error = QObject::tr("Disable or remove %1 before installing this version.").arg(conflicts.first()->getName());
        return false;
    }
    if (uid == g_minecraft && version != base) {
        for (int row = 0; row < profile->rowCount(); ++row) {
            const auto installed = profile->getComponent(row);
            if (!loaderFor(installed->getID()) || !installed->isEnabled()) {
                continue;
            }
            const auto& requirements = installed->cachedRequirements();
            const bool incompatible = std::ranges::any_of(requirements, [&version](const auto& requirement) {
                return requirement.uid == g_minecraft && !requirement.equalsVersion.isEmpty() && requirement.equalsVersion != version;
            });
            if (incompatible) {
                error = QObject::tr("Disable or remove %1 before changing Minecraft versions.").arg(installed->getName());
                return false;
            }
        }
    }
    if (component) {
        const auto override = overrideFile(instance, component);
        if (override.filePath().isEmpty() || override.isFile() || component->isCustom()) {
            error = QObject::tr("Revert this component's override before changing its version.");
            return false;
        }
    }
    if (!profile->selectComponentVersion(*selected, loaderFor(uid).has_value())) {
        error = QObject::tr("Sheep could not set the component version.");
        return false;
    }
    return true;
}
}  // namespace

bool instanceHasTrait(const MinecraftInstance* instance, const QString& trait)
{
    auto* profile = instance->getPackProfile();
    // Read component rows after a cold start without resolving or downloading metadata.
    profile->storedComponentVersion(g_minecraft);
    for (int row = 0; row < profile->rowCount(); ++row) {
        const auto component = profile->getComponent(row);
        if (!component->isEnabled()) {
            continue;
        }
        if (const auto loaded = component->getVersionFile()) {
            if (loaded->traits.contains(trait)) {
                return true;
            }
            continue;
        }

        const auto patch = overrideFile(instance, component);
        if (patch.filePath().isEmpty()) {
            continue;
        }
        const auto source = patch.isFile() ? patch : cachedVersionFile(component);
        const auto document = readComponentDocument(source);
        if (!document.isObject()) {
            continue;
        }
        const auto version = OneSixVersionFormat::versionFileFromJson(document, source.fileName(), document.object().contains("order"));
        if (version && (*version)->traits.contains(trait)) {
            return true;
        }
    }
    return false;
}

QJsonObject instanceVersions(MinecraftInstance* instance, const QJsonObject& params, QString& error)
{
    auto* profile = instance->getPackProfile();
    const auto action = params.value("action").toString();
    if (action.isEmpty()) {
        profile->storedComponentVersion(g_minecraft);
        return snapshot(instance, profile);
    }
    if (profile->getCurrentTask()) {
        error = QObject::tr("Wait for Sheep to finish resolving the instance components before editing them.");
        return {};
    }
    if (action == "open") {
        // Inspection must reflect disk without resolving or rewriting component metadata.
        if (!profile->reloadLocal()) {
            error = QObject::tr("Could not reload the instance’s component profile.");
            return {};
        }
        return snapshot(instance, profile);
    }
    if (action == "reload") {
        Task::Ptr resolution;
        if (const auto result = profile->reload(Net::Mode::Online, &resolution); !result) {
            error = QObject::tr("Could not reload the instance’s component profile.");
            return {};
        }
        if (resolution && resolution->isFinished()) {
            instance->saveNow();
            if (profile->hasExternalChanges()) {
                error = QObject::tr("The component profile changed while reloading. Reload Components to try again.");
                return {};
            }
        }
        auto updated = snapshot(instance, profile);
        if (resolution && resolution->isFinished() && !resolution->wasSuccessful()) {
            updated.insert("warning", QObject::tr("Could not resolve the reloaded components. %1").arg(resolution->failReason()));
        }
        return updated;
    }
    profile->storedComponentVersion(g_minecraft);
    const auto uid = params.value("uid").toString();
    if (action == "install-preview" || (action == "set" && params.contains("resolutions"))) {
        const QDir root(instance->instanceRoot());
        const QFileInfo patch(profile->patchFilePathForUid(uid));
        if (!loaderFor(uid) || !safeDestinationDirectory(root.filePath("patches")) || patch.isSymLink() || patch.exists()) {
            error = QObject::tr("The loader override path is unavailable or already in use.");
            return {};
        }
        QFile file(root.filePath("mmc-pack.json"));
        const QFileInfo info(file);
        QCryptographicHash hash(QCryptographicHash::Sha256);
        if (profile->saveIsScheduled() || info.isSymLink() || !info.isFile() || !file.open(QIODevice::ReadOnly) || !hash.addData(&file)) {
            error = QObject::tr("The instance profile is unavailable or has pending changes. Try again.");
            return {};
        }
        const auto revision = QString::fromLatin1(hash.result().toHex());
        if ((action == "set" && params.value("revision").toString() != revision) || !profile->reloadLocal()) {
            error = QObject::tr("The instance profile changed or could not be read. Review the installation again.");
            return {};
        }
        if (action == "install-preview") {
            auto preview = previewLoaderInstall(instance, profile, uid, params.value("version").toString(), error);
            if (error.isEmpty()) {
                preview.insert("revision", revision);
            }
            return preview;
        }
    } else if (profile->hasExternalChanges()) {
        error = QObject::tr("The component profile changed on disk. Reload Components before editing it.");
        return {};
    }
    if (action == "add-empty") {
        const auto name = params.value("name").toString().trimmed();
        if (name.isEmpty() || name.size() > 128 ||
            std::ranges::any_of(name, [](QChar character) { return character.category() == QChar::Other_Control; })) {
            error = QObject::tr("Enter a component name of at most 128 characters.");
            return {};
        }
        if (!validNewComponent(instance, profile, uid, error)) {
            return {};
        }
        if (!profile->installEmpty(uid, name)) {
            error = QObject::tr("Sheep could not create the empty component.");
            return {};
        }
    } else if (action == "import-json") {
        if (!importComponent(instance, profile, params, error)) {
            return {};
        }
    } else if (action == "add-jar-mod" || action == "replace-jar" || action == "add-agent") {
        if (!installLocalJar(instance, profile, action, params, error)) {
            return {};
        }
    } else if (!safeUid(uid)) {
        error = QObject::tr("Invalid component identifier.");
        return {};
    } else if (action == "set") {
        if (!setVersion(instance, profile, uid, params, error)) {
            return {};
        }
    } else {
        int row = 0;
        while (row < profile->rowCount() && profile->getComponent(row)->getID() != uid) {
            ++row;
        }
        const auto component = profile->getComponent(row);
        if (!component) {
            error = QObject::tr("The component is no longer installed.");
            return {};
        }
        const auto override = overrideFile(instance, component);
        if (override.filePath().isEmpty()) {
            error = QObject::tr("The component's override path is unavailable.");
            return {};
        }
        if (action == "open-override") {
            if (!override.isFile() || !APPLICATION->openJsonEditor(override.absoluteFilePath())) {
                error = QObject::tr("Could not open the component override in the JSON editor.");
                return {};
            }
            return snapshot(instance, profile);
        }
        bool success = false;
        if (action == "remove" && component->isRemovable()) {
            success = profile->remove(row);
        } else if (action == "customize" && !override.exists() && loadCachedComponent(component)) {
            success = profile->customize(row);
        } else if (action == "revert" && hasCatalog(profile, uid) && override.size() <= g_maxPatchBytes) {
            APPLICATION->metadataIndex()->get(uid);
            success = profile->revertToBase(row, true);
        } else if ((action == "enable" || action == "disable") && component->canBeDisabled()) {
            if (action == "enable") {
                for (const auto& conflict : component->cachedConflicts()) {
                    if (const auto installed = profile->getComponent(conflict.uid); installed && installed->isEnabled()) {
                        error = QObject::tr("Disable or remove %1 before enabling this component.").arg(installed->getName());
                        return {};
                    }
                }
            }
            const bool enabled = action == "enable";
            success = component->isEnabled() == enabled || component->setEnabled(enabled);
        } else if (action == "move") {
            const auto targetUid = params.value("targetUid").toString();
            int target = 0;
            while (target < profile->rowCount() && profile->getComponent(target)->getID() != targetUid) {
                ++target;
            }
            if (!safeUid(targetUid) || target == profile->rowCount() || target == row) {
                error = QObject::tr("Choose a different installed component as the drop target.");
                return {};
            }
            for (int position = std::min(row, target); position <= std::max(row, target); ++position) {
                if (!profile->getComponent(position)->isMoveable()) {
                    error = QObject::tr("Components cannot be moved past a fixed component.");
                    return {};
                }
            }
            const int step = target < row ? -1 : 1;
            for (int position = row; position != target; position += step) {
                profile->move(position, step < 0 ? PackProfile::MoveUp : PackProfile::MoveDown);
            }
            success = true;
        } else if (action == "up" || action == "down") {
            const auto peer = row + (action == "up" ? -1 : 1);
            if (const auto adjacent = peer >= 0 ? profile->getComponent(peer) : nullptr;
                adjacent && adjacent->isMoveable() && component->isMoveable()) {
                profile->move(row, action == "up" ? PackProfile::MoveUp : PackProfile::MoveDown);
                success = true;
            }
        }
        if (!success) {
            error = QObject::tr("Sheep could not apply this operation to the selected component.");
            return {};
        }
    }
    profile->invalidateLaunchProfile();
    instance->saveNow();
    if (profile->hasExternalChanges()) {
        error = QObject::tr("The component profile changed while editing. Reload Components to try again.");
        return {};
    }
    return snapshot(instance, profile);
}

QJsonArray installableLoaders()
{
    QJsonArray loaders;
    for (const auto loader : ModLoaderType::all()) {
        if (const auto uid = loader.componentId()) {
            loaders.append(QJsonObject{ { "uid", *uid }, { "name", loader.displayName() } });
        }
    }
    return loaders;
}

BaseVersion::Ptr selectedLoaderVersion(const QString& uid, const QString& version, const QString& minecraftVersion)
{
    if (!loaderFor(uid) || !loaderSupported(uid, minecraftVersion) || version.isEmpty()) {
        return {};
    }
    const auto list = APPLICATION->metadataIndex()->get(uid);
    if (list->status() == Meta::BaseEntity::LoadStatus::NotLoaded || !list->hasVersion(version)) {
        return {};
    }
    const auto selected = list->getVersion(version);
    return supportsMinecraft(selected, minecraftVersion) ? selected : nullptr;
}

namespace {
void loadCatalog(const QString& uid, const QString& base, bool refresh, std::function<void(QJsonObject, QString)> reply)
{
    const auto list = APPLICATION->metadataIndex()->get(uid);
    if (!refresh && list->isLoaded()) {
        reply(catalogResult(list, base), {});
        return;
    }
    const auto task = !refresh && QFileInfo(FS::PathCombine("meta", list->localFilename())).isFile() ? list->loadTask(Net::Mode::Offline)
                                                                                                     : list->getLoadTask(refresh);
    QObject::connect(
        task.get(), &Task::finished, APPLICATION,
        [base, list, task, reply = std::move(reply)] {
            if (!task->wasSuccessful()) {
                reply({}, task->failReason().isEmpty() ? QObject::tr("Sheep could not load the version catalog.") : task->failReason());
                return;
            }
            reply(catalogResult(list, base), {});
        },
        Qt::SingleShotConnection);
    if (!task->isRunning()) {
        task->start();
    }
}

}  // namespace

void loadLoaderVersions(const QJsonObject& params, std::function<void(QJsonObject, QString)> reply)
{
    const auto uid = params.value("uid").toString();
    const auto base = params.value("version").toString();
    if (!loaderFor(uid) || base.isEmpty() || !APPLICATION->metadataIndex()->get(g_minecraft)->hasVersion(base)) {
        reply({}, QObject::tr("Choose a valid Minecraft version and mod loader."));
        return;
    }
    if (!loaderSupported(uid, base)) {
        reply({ { "choices", QJsonArray{} } }, {});
        return;
    }
    loadCatalog(uid, base, params.value("refresh").toBool(), std::move(reply));
}

void loadInstanceVersionCatalog(MinecraftInstance* instance, const QJsonObject& params, std::function<void(QJsonObject, QString)> reply)
{
    const auto uid = params.value("uid").toString();
    auto* profile = instance->getPackProfile();
    const auto base = profile->storedComponentVersion(g_minecraft);
    if (!canChooseVersion(profile, uid) || !loaderSupported(uid, base)) {
        reply({}, QObject::tr("This component has no version catalog for the current Minecraft version."));
        return;
    }
    const QPointer<MinecraftInstance> guard(instance);
    loadCatalog(uid, base, params.value("refresh").toBool(),
                [uid, base, guard, reply = std::move(reply)](QJsonObject result, const QString& error) {
                    if (!guard || guard->getPackProfile()->storedComponentVersion(g_minecraft) != base) {
                        reply({}, QObject::tr("The instance changed while loading versions."));
                        return;
                    }
                    if (error.isEmpty() && (uid == "org.lwjgl" || uid == "org.lwjgl3")) {
                        if (const auto component = guard->getPackProfile()->getComponent(g_minecraft)) {
                            const auto& requirements = component->cachedRequirements();
                            const auto requirement = std::ranges::find(requirements, uid, &Meta::Require::uid);
                            if (requirement != requirements.end()) {
                                const auto version =
                                    requirement->equalsVersion.isEmpty() ? requirement->suggests : requirement->equalsVersion;
                                const auto choices = result.value("choices").toArray();
                                if (std::ranges::any_of(choices, [&version](const auto& choice) {
                                        return choice.toObject().value("version").toString() == version;
                                    })) {
                                    result.insert("recommendedForMinecraft", version);
                                }
                            }
                        }
                    }
                    reply(result, error);
                });
}
}  // namespace Sheep

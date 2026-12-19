// SPDX-License-Identifier: GPL-3.0-only

#include "InstanceDownloads.h"
#include "FileDescriptor.h"

#include <dirent.h>
#include <fcntl.h>
#include <sys/stat.h>
#include <unistd.h>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QJsonArray>
#include <QJsonDocument>
#include <QMap>
#include <QPointer>
#include <QRegularExpression>
#include <QTemporaryDir>
#include <QUuid>
#include <algorithm>
#include <cerrno>
#include <iterator>
#include <memory>
#include <utility>

#include <QDateTime>
#include "Application.h"
#include "BuildConfig.h"
#include "InstanceContent.h"
#include "InstanceDownloadPolicy.h"
#include "Json.h"
#include "ModrinthRequest.h"
#include "ResourceDownloadTask.h"
#include "minecraft/MinecraftInstance.h"
#include "minecraft/PackProfile.h"
#include "minecraft/mod/tasks/GetModDependenciesTask.h"
#include "modplatform/modrinth/ModrinthAPI.h"
#include "modplatform/packwiz/Packwiz.h"
#include "net/FileSink.h"

namespace Sheep {
namespace {

using Reply = std::function<void(QJsonObject, QString)>;

constexpr qsizetype g_maxVersions = 80;
constexpr qsizetype g_maxArtifactBytes = 256LL * 1024 * 1024;
constexpr int g_directoryFlags = O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC;

QString tr(const char* text)
{
    return QCoreApplication::translate("InstanceDownloads", text);
}

struct Catalog {
    ModPlatform::ResourceType type = ModPlatform::ResourceType::Unknown;
    QString gameVersion;
    QSet<ModLoaderType> loaders;
    QString instanceRoot;
    QString destination;
    bool worldDestination = false;
    QString worldIdentity;
    QString updateProject;
    QString indexFile;
    bool rootIndex = false;
    bool updating = false;
    bool updateLocked = false;
    std::function<bool()> updateStillValid;
    QList<ModPlatform::IndexedVersionType> releaseTypes;
    bool automaticDependencies = false;
};

const ResourceAPI& provider()
{
    return ModrinthAPI::get();
}

bool validId(const QString& id)
{
    static const QRegularExpression s_pattern(QStringLiteral("\\A[A-Za-z0-9_-]{1,64}\\z"));
    return s_pattern.match(id).hasMatch();
}

ModPlatform::ResourceType sectionType(const QString& section)
{
    if (section == "mods") {
        return ModPlatform::ResourceType::Mod;
    }
    if (section == "resourcepacks") {
        return ModPlatform::ResourceType::ResourcePack;
    }
    if (section == "texturepacks") {
        return ModPlatform::ResourceType::TexturePack;
    }
    if (section == "shaderpacks") {
        return ModPlatform::ResourceType::ShaderPack;
    }
    if (section == "datapacks") {
        return ModPlatform::ResourceType::DataPack;
    }
    return ModPlatform::ResourceType::Unknown;
}

ModPlatform::ResourceType providerType(ModPlatform::ResourceType type)
{
    return type == ModPlatform::ResourceType::TexturePack ? ModPlatform::ResourceType::ResourcePack : type;
}

QString destinationFor(MinecraftInstance* instance, ModPlatform::ResourceType type)
{
    switch (type) {
        case ModPlatform::ResourceType::Mod:
            return instance->modsRoot();
        case ModPlatform::ResourceType::ResourcePack:
            return instance->resourcePacksDir();
        case ModPlatform::ResourceType::TexturePack:
            return instance->texturePacksDir();
        case ModPlatform::ResourceType::ShaderPack:
            return instance->shaderPacksDir();
        case ModPlatform::ResourceType::DataPack:
            return instance->settings()->get("GlobalDataPacksEnabled").toBool() ? instance->dataPacksDir() : QString{};
        default:
            return {};
    }
}

bool artifactUrl(const QUrl& url)
{
    return url.isValid() && url.scheme() == "https" && url.host() == BuildConfig.MODRINTH_DOWNLOAD_HOST && url.userInfo().isEmpty() &&
           (url.port() == -1 || url.port() == 443);
}

bool artifactName(const QString& name, ModPlatform::ResourceType type)
{
    if (name.isEmpty() || name.startsWith(u'.') || name.toUtf8().size() > 255 || name.contains(u'/') || name.contains(u'\\') ||
        std::ranges::any_of(name, [](QChar c) { return c.category() == QChar::Other_Control; })) {
        return false;
    }
    const auto extension = QFileInfo(name).suffix().toLower();
    return extension == "zip" || (type == ModPlatform::ResourceType::Mod && (extension == "jar" || extension == "litemod"));
}

std::optional<QCryptographicHash::Algorithm> artifactHash(const ModPlatform::IndexedVersion& version)
{
    static const QRegularExpression s_hex(QStringLiteral("\\A[0-9a-fA-F]+\\z"));
    if (!s_hex.match(version.hash).hasMatch()) {
        return {};
    }
    if (version.hashType == "sha512" && version.hash.size() == 128) {
        return QCryptographicHash::Sha512;
    }
    if (version.hashType == "sha1" && version.hash.size() == 40) {
        return QCryptographicHash::Sha1;
    }
    return {};
}

QJsonArray requiredDependencies(const ModPlatform::IndexedVersion& version)
{
    QJsonArray required;
    for (const auto& dependency : version.dependencies) {
        if (dependency.type == ModPlatform::DependencyType::REQUIRED) {
            required.append(
                QJsonObject{ { "projectId", dependency.addonId.toString().left(64) }, { "versionId", dependency.version.left(64) } });
        }
    }
    return required;
}

bool installableVersion(const ModPlatform::IndexedVersion& version, const Catalog& catalog, const QString& projectId)
{
    return version.addonId.toString() == projectId && validId(version.fileId.toString()) &&
           version.mcVersion.contains(catalog.gameVersion) &&
           (catalog.type != ModPlatform::ResourceType::Mod || version.loaders.intersects(catalog.loaders)) &&
           artifactUrl(QUrl(version.downloadUrl)) && artifactName(version.fileName, catalog.type) && artifactHash(version).has_value();
}

void fetchVersions(const Catalog& catalog, const QString& requestedProject, QObject* context, auto reply, bool includeChangelog = false)
{
    const QPointer guardedContext(context);
    publicModrinthRequest<ModPlatform::IndexedPack>(
        provider().getProject(requestedProject), context,
        [catalog, reply = std::move(reply), guardedContext, includeChangelog](ModPlatform::IndexedPack project,
                                                                              const QString& error) mutable {
            if (!error.isEmpty()) {
                reply({}, {}, error);
                return;
            }
            if (!guardedContext) {
                return;
            }
            const auto projectId = project.addonId.toString();
            if (project.resourceType != providerType(catalog.type) || !validId(projectId)) {
                reply({}, {}, tr("This Modrinth project does not match the instance content type."));
                return;
            }

            auto pack = std::make_shared<ModPlatform::IndexedPack>(std::move(project));
            const auto url = provider().getVersionsURL({
                .pack = pack,
                .mcVersions = std::vector<Version>{ Version(catalog.gameVersion) },
                .loaders = catalog.loaders,
                .resourceType = catalog.type,
                .includeChangelog = includeChangelog,
            });
            if (!url) {
                reply({}, {}, tr("Modrinth did not provide a version catalog."));
                return;
            }

            Net::RPC::Spec<QList<ModPlatform::IndexedVersion>> spec{
                { .url = QUrl(*url) },
                [catalog, projectId](const QByteArray& bytes) -> Result<QList<ModPlatform::IndexedVersion>> {
                    const auto doc = QJsonDocument::fromJson(bytes);
                    if (!doc.isArray()) {
                        return std::unexpected(tr("Modrinth returned an invalid version catalog."));
                    }
                    QList<ModPlatform::IndexedVersion> versions;
                    for (const auto& entry : doc.array()) {
                        auto object = entry.toObject();
                        auto version = provider().loadIndexedPackVersion(object, catalog.type);
                        if (version && installableVersion(*version, catalog, projectId)) {
                            versions.append(std::move(*version));
                        }
                    }
                    std::ranges::sort(versions, [](const ModPlatform::IndexedVersion& a, const ModPlatform::IndexedVersion& b) {
                        return a.date == b.date ? a.fileId.toString() < b.fileId.toString() : a.date > b.date;
                    });
                    return versions;
                },
            };
            publicModrinthRequest<QList<ModPlatform::IndexedVersion>>(
                std::move(spec), guardedContext.data(),
                [pack = std::move(pack), reply = std::move(reply)](const QList<ModPlatform::IndexedVersion>& versions,
                                                                   const QString& error) mutable {
                    reply(std::move(pack), versions, error);
                });
        });
}

struct Directory {
    int descriptor = -1;
    ~Directory()
    {
        if (descriptor >= 0) {
            ::close(descriptor);
        }
    }
};

QStringList destinationParts(const Catalog& catalog)
{
    if (catalog.instanceRoot.isEmpty() || catalog.destination.isEmpty()) {
        return {};
    }
    const auto relative = QDir(catalog.instanceRoot).relativeFilePath(QDir::cleanPath(catalog.destination));
    auto parts = relative.split('/', Qt::SkipEmptyParts);
    if (QDir::isAbsolutePath(relative) || parts.contains(".") || parts.contains("..")) {
        return {};
    }
    return parts;
}

bool openDestination(const Catalog& catalog, Directory& directory, bool create = true)
{
    const auto parts = destinationParts(catalog);
    if (parts.isEmpty()) {
        return false;
    }
    directory.descriptor = openFile(QFile::encodeName(catalog.instanceRoot).constData(), g_directoryFlags);
    for (qsizetype index = 0; index < parts.size(); ++index) {
        if (directory.descriptor == -1) {
            return false;
        }
        const bool finalPart = index == parts.size() - 1;
        if (finalPart && catalog.worldDestination) {
            struct stat identity = {};
            if (::fstat(directory.descriptor, &identity) != 0 ||
                catalog.worldIdentity != QString("%1:%2").arg(identity.st_dev).arg(identity.st_ino)) {
                return false;
            }
            struct stat level = {};
            if (::fstatat(directory.descriptor, "level.dat", &level, AT_SYMLINK_NOFOLLOW) != 0 || !S_ISREG(level.st_mode)) {
                return false;
            }
        }
        const auto name = QFile::encodeName(parts[index]);
        int next = openFileAt(directory.descriptor, name.constData(), g_directoryFlags);
        if (next == -1 && errno == ENOENT && create && (!catalog.worldDestination || finalPart)) {
            if (::mkdirat(directory.descriptor, name.constData(), 0700) == 0 || errno == EEXIST) {
                next = openFileAt(directory.descriptor, name.constData(), g_directoryFlags);
            }
        }
        ::close(directory.descriptor);
        directory.descriptor = next;
    }
    return directory.descriptor != -1;
}

struct Source {
    QString filename;
    QString sha512;
};

QString enabledName(const QString& filename)
{
    return filename.endsWith(".disabled") ? filename.chopped(9) : filename;
}

bool validHash(const QString& hash)
{
    static const QRegularExpression s_pattern(QStringLiteral("\\A[0-9a-f]{128}\\z"));
    return s_pattern.match(hash).hasMatch();
}

struct Fingerprint {
    QString sha512;
    QString sha1;
    struct stat info = {};
};

std::optional<Fingerprint> fingerprint(int directory, const QString& filename, bool includeSha1 = false)
{
    const auto name = QFile::encodeName(filename);
    const int fd = openFileAt(directory, name.constData(), O_RDONLY | O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC);
    if (fd == -1) {
        return {};
    }
    QFile file;
    if (!file.open(fd, QIODevice::ReadOnly, QFileDevice::AutoCloseHandle)) {
        ::close(fd);
        return {};
    }

    Fingerprint result;
    if (::fstat(fd, &result.info) != 0 || !S_ISREG(result.info.st_mode) || (!includeSha1 && result.info.st_nlink != 1) ||
        result.info.st_size <= 0 || result.info.st_size > g_maxArtifactBytes) {
        return {};
    }
    QCryptographicHash hash(QCryptographicHash::Sha512);
    QCryptographicHash sha1(QCryptographicHash::Sha1);
    for (off_t remaining = result.info.st_size; remaining > 0;) {
        const auto chunk = file.read(qMin<off_t>(remaining, 256LL * 1024));
        if (chunk.isEmpty()) {
            return {};
        }
        hash.addData(chunk);
        if (includeSha1) {
            sha1.addData(chunk);
        }
        remaining -= chunk.size();
    }
    struct stat after = {};
    if (::fstat(fd, &after) != 0 || after.st_size != result.info.st_size || after.st_mtime != result.info.st_mtime ||
        after.st_ctime != result.info.st_ctime) {
        return {};
    }
    result.sha512 = QString::fromLatin1(hash.result().toHex());
    if (includeSha1) {
        result.sha1 = QString::fromLatin1(sha1.result().toHex());
    }
    return result;
}

void identifyVersion(const QString& sha512, QObject* context, std::function<void(ModPlatform::IndexedVersion, QString)> reply)
{
    // Only a content hash is sent. The local file and filename remain on disk.
    Net::RPC::Spec<ModPlatform::IndexedVersion> spec{
        { .url = QUrl(BuildConfig.MODRINTH_PROD_URL + "/version_file/" + sha512 + "?algorithm=sha512") },
        [sha512](const QByteArray& bytes) -> Result<ModPlatform::IndexedVersion> {
            const auto doc = QJsonDocument::fromJson(bytes);
            if (!doc.isObject()) {
                return std::unexpected(tr("Modrinth returned an invalid identification response."));
            }
            auto object = doc.object();
            const auto files = object.value("files").toArray();
            if (!std::ranges::any_of(files, [&](const QJsonValue& file) {
                    return file["hashes"]["sha512"].toString().compare(sha512, Qt::CaseInsensitive) == 0;
                })) {
                return std::unexpected(tr("The identified version does not contain the selected file."));
            }
            auto version = provider().loadIndexedPackVersion(object, ModPlatform::ResourceType::Mod);
            if (!version || !validId(version->addonId.toString()) || !validId(version->fileId.toString())) {
                return std::unexpected(tr("Modrinth did not identify this file."));
            }
            return version;
        },
    };
    publicModrinthRequest<ModPlatform::IndexedVersion>(std::move(spec), context, std::move(reply));
}

using PlannedResource = GetModDependenciesTask::PackDependency;

QString planName(const QString& name)
{
    auto text = name.left(128);
    if (!text.isEmpty() && text.at(text.size() - 1).isHighSurrogate()) {
        text.chop(1);
    }
    return text;
}

struct InstallPlan {
    QList<PlannedResource> dependencies;
    QJsonArray satisfiedDependencies;
    QHash<QString, QStringList> requiredBy;
    QJsonArray manualDependencies;
    qsizetype manualCount = 0;

    QJsonObject toJson() const
    {
        QJsonArray files;
        for (const auto& dependency : dependencies) {
            const auto& item = dependency.version;
            files.append(QJsonObject{
                { "projectId", item.addonId.toString() },
                { "versionId", item.fileId.toString() },
                { "name", planName(dependency.pack->name) },
                { "filename", item.fileName },
                { "hash", item.hash },
                { "requiredBy", QJsonArray::fromStringList(requiredBy.value(item.addonId.toString())) },
                { "hashType", item.hashType },
            });
        }
        return {
            { "dependencies", files },
            { "satisfiedDependencies", satisfiedDependencies },
            { "manualDependencies", manualDependencies },
            { "manualCount", manualCount },
        };
    }
};

Result<InstanceDownloadPolicy::InstalledHashes> installedHashes(const Catalog& catalog, QMap<QString, QString>* enabledFiles = nullptr)
{
    Directory folder;
    if (!openDestination(catalog, folder, false)) {
        if (QFileInfo::exists(catalog.destination) || QFileInfo(catalog.destination).isSymLink()) {
            return std::unexpected(tr("The mods folder could not be checked safely."));
        }
        return InstanceDownloadPolicy::InstalledHashes{};
    }
    const int scan = ::dup(folder.descriptor);
    if (scan == -1) {
        return std::unexpected(tr("The mods folder could not be read."));
    }
    const std::unique_ptr<DIR, decltype(&::closedir)> entries(::fdopendir(scan), ::closedir);
    if (!entries) {
        ::close(scan);
        return std::unexpected(tr("The mods folder could not be read."));
    }
    InstanceDownloadPolicy::InstalledHashes hashes;
    constexpr off_t maxScanBytes = 1024LL * 1024 * 1024;
    off_t bytes = 0;
    int count = 0;
    for (;;) {
        errno = 0;
        const auto* entry = ::readdir(entries.get());
        if (!entry) {
            if (errno != 0) {
                return std::unexpected(tr("The mods folder could not be read."));
            }
            break;
        }
        const auto filename = QFile::decodeName(std::data(entry->d_name));
        if (!artifactName(enabledName(filename), ModPlatform::ResourceType::Mod)) {
            continue;
        }
        struct stat info = {};
        if (::fstatat(folder.descriptor, std::data(entry->d_name), &info, AT_SYMLINK_NOFOLLOW) != 0 || !S_ISREG(info.st_mode)) {
            continue;
        }
        if (++count > 1024 || info.st_size > maxScanBytes - bytes) {
            return std::unexpected(tr("The mods folder is too large to check for installed dependencies."));
        }
        bytes += info.st_size;
        const auto file = fingerprint(folder.descriptor, filename, true);
        const bool enabled = filename == enabledName(filename);
        if (enabledFiles) {
            enabledFiles->insert(filename, file && enabled && file->info.st_nlink == 1 ? file->sha512 : QString{});
        }
        if (!file) {
            continue;
        }
        if (enabled) {
            ++hashes.enabled[file->sha512];
            ++hashes.enabled[file->sha1];
            hashes.filenames.insert(file->sha512, filename);
            hashes.filenames.insert(file->sha1, filename);
        } else {
            hashes.disabled.insert(file->sha512);
            hashes.disabled.insert(file->sha1);
        }
    }
    return hashes;
}

void resolveDependencies(const Catalog& catalog,
                         QList<std::shared_ptr<PlannedResource>> selected,
                         InstanceDownloadPolicy::InstalledHashes hashes,
                         const QObject* context,
                         std::function<void(InstallPlan, QString)> complete)
{
    using Resolver = GetModDependenciesTask;
    const auto filenames = std::move(hashes.filenames);
    auto verify = [catalog, hashes = std::move(hashes)](
                      const ModPlatform::Dependency& requirement,
                      const QList<ModPlatform::IndexedVersion>& candidates) -> Result<Resolver::VerifiedSelection> {
        const auto project = requirement.addonId.toString();
        const auto& pin = requirement.version;
        if (project.isEmpty()) {
            if (candidates.size() == 1 && validId(candidates.front().addonId.toString()) && candidates.front().fileId.toString() == pin) {
                return Resolver::VerifiedSelection{ .version = candidates.front(), .installed = false };
            }
            return std::unexpected(tr("Modrinth did not provide required version %1.").arg(pin));
        }

        QList<ModPlatform::IndexedVersion> compatible;
        for (const auto& candidate : candidates) {
            if (installableVersion(candidate, catalog, project)) {
                compatible.append(candidate);
            }
        }
        const auto selection = InstanceDownloadPolicy::selectDependency(compatible, pin, catalog.releaseTypes, hashes);
        if (!selection) {
            const auto message =
                selection.error() == InstanceDownloadPolicy::DependencyError::InstalledConflict
                    ? tr("The instance already has a disabled, duplicate, or different version of required Modrinth project %1.")
                    : tr("No compatible version of required Modrinth project %1 is available for this instance and its update channels.");
            return std::unexpected(message.arg(project));
        }
        return Resolver::VerifiedSelection{ .version = *selection->version, .installed = selection->installed };
    };
    const bool includeParents = selected.size() <= 24;
    const auto task = makeShared<Resolver>(Version(catalog.gameVersion), catalog.loaders, std::move(selected), std::move(verify));
    QObject::connect(
        task.get(), &Task::finished, context,
        [task, includeParents, filenames, complete = std::move(complete)] mutable {
            if (!task->wasSuccessful()) {
                const auto reason = task->failReason();
                complete({}, reason.isEmpty() ? tr("Could not resolve the required Modrinth dependencies.") : reason);
                return;
            }
            InstallPlan plan;
            const auto info = includeParents ? task->getExtraInfo() : decltype(task->getExtraInfo()){};
            for (auto it = info.cbegin(); it != info.cend(); ++it) {
                auto parents = it.value().requiredByNames;
                for (auto& parent : parents) {
                    parent = planName(parent);
                }
                plan.requiredBy.insert(it.key(), parents);
            }
            for (const auto& dependency : task->getDependecies()) {
                const auto id = dependency->pack->addonId.toString();
                if (dependency->installed) {
                    const auto& version = dependency->version;
                    plan.satisfiedDependencies.append(QJsonObject{
                        { "projectId", id },
                        { "name", planName(dependency->pack->name) },
                        { "filename", filenames.value(version.hash.toLower()) },
                        { "versionId", version.fileId.toString() },
                        { "hash", version.hash },
                        { "hashType", version.hashType },
                        { "requiredBy", QJsonArray::fromStringList(plan.requiredBy.value(id)) },
                    });
                } else {
                    plan.dependencies.append(*dependency);
                }
            }
            complete(std::move(plan), {});
        },
        Qt::SingleShotConnection);
    task->start();
}

void verifyInstalledDependencies(const Catalog& catalog, const QJsonArray& selection, const QObject* context, Reply reply)
{
    QMap<QString, QString> files;
    auto hashes = installedHashes(catalog, &files);
    if (!hashes) {
        reply({}, hashes.error());
        return;
    }

    QSet<QString> ids;
    for (const auto& value : selection) {
        const auto name = value.toString();
        if (!artifactName(enabledName(name), ModPlatform::ResourceType::Mod) || !files.contains(name) || ids.contains(name)) {
            reply({}, tr("Some selected mods are missing or unreadable. Reopen the mod list and select them again."));
            return;
        }
        ids.insert(name);
    }

    QSet<QString> requestedHashes;
    for (auto file = files.begin(); file != files.end();) {
        if (!ids.isEmpty() && !ids.contains(file.key())) {
            file = files.erase(file);
        } else {
            if (!file.value().isEmpty()) {
                requestedHashes.insert(file.value());
            }
            ++file;
        }
    }

    if (files.isEmpty()) {
        reply({}, tr("There are no installed mods to check."));
        return;
    }
    if (requestedHashes.isEmpty()) {
        reply({ { "checked", 0 }, { "unchecked", QJsonArray::fromStringList(files.keys()) }, { "missing", QJsonArray{} } }, {});
        return;
    }

    constexpr qsizetype maxLookupBytes = 16LL * 1024 * 1024;
    auto [lookup, response] =
        ModrinthAPI::currentVersions(requestedHashes.values(), "sha512", Net::Request::Option::NoOptions, maxLookupBytes);
    QObject::connect(
        lookup.get(), &Task::finished, context,
        [catalog, context, lookup, response, files, hashes = std::move(*hashes), reply = std::move(reply)] mutable {
            if (!lookup->wasSuccessful()) {
                reply({}, tr("Could not check installed mods on Modrinth. Try again."));
                return;
            }
            const auto index = QJsonDocument::fromJson(*response);
            if (!index.isObject()) {
                reply({}, tr("Modrinth returned an invalid version lookup."));
                return;
            }

            const auto versions = index.object();
            QList<std::shared_ptr<PlannedResource>> roots;
            QSet<QString> projectIds;
            QJsonArray unchecked;
            QJsonArray checkedMods;
            for (auto file = files.cbegin(); file != files.cend(); ++file) {
                auto entry = versions.value(file.value()).toObject();
                const auto artifacts = entry.value("files").toArray();
                if (file.value().isEmpty() || !std::ranges::any_of(artifacts, [&](const QJsonValue& artifact) {
                        return artifact["hashes"]["sha512"].toString().compare(file.value(), Qt::CaseInsensitive) == 0;
                    })) {
                    unchecked.append(file.key());
                    continue;
                }
                const auto version = provider().loadIndexedPackVersion(entry, ModPlatform::ResourceType::Mod);
                if (!version || !validId(version->addonId.toString()) ||
                    !installableVersion(*version, catalog, version->addonId.toString())) {
                    unchecked.append(file.key());
                    continue;
                }

                const auto project = version->addonId.toString();
                if (projectIds.contains(project) || hashes.enabled.value(file.value()) > 1 || hashes.disabled.contains(file.value())) {
                    reply({}, tr("A selected Modrinth project has duplicate or disabled copies."));
                    return;
                }
                projectIds.insert(project);
                checkedMods.append(QJsonObject{
                    { "filename", file.key() },
                    { "version", version->version.left(128) },
                });
                auto pack = std::make_shared<ModPlatform::IndexedPack>();
                pack->addonId = project;
                pack->name = file.key();
                pack->provider = ModPlatform::ResourceProvider::MODRINTH;
                pack->resourceType = ModPlatform::ResourceType::Mod;
                roots.append(std::make_shared<PlannedResource>(std::move(pack), *version));
            }

            const auto checked = roots.size();
            if (roots.isEmpty()) {
                reply({ { "checked", checked }, { "unchecked", unchecked }, { "missing", QJsonArray{} } }, {});
                return;
            }
            resolveDependencies(
                catalog, std::move(roots), std::move(hashes), context,
                [checked, unchecked, checkedMods = std::move(checkedMods), reply = std::move(reply)](const InstallPlan& plan,
                                                                                                     const QString& error) mutable {
                    if (!error.isEmpty()) {
                        reply({}, error);
                        return;
                    }
                    QJsonArray missing;
                    for (const auto& required : plan.dependencies) {
                        missing.append(QJsonObject{
                            { "name", required.pack->name.left(128) },
                            { "filename", required.version.fileName },
                            { "version", required.version.version.left(128) },
                        });
                    }
                    reply({ { "checked", checked }, { "checkedMods", checkedMods }, { "unchecked", unchecked }, { "missing", missing } },
                          {});
                });
        },
        Qt::SingleShotConnection);
    lookup->start();
}

QString homepage(ModPlatform::ResourceType type, const QString& project)
{
    return QString("https://modrinth.com/%1/%2").arg(Modrinth::Parse::resourceTypeParameter(providerType(type)), project);
}

bool sameFileAt(int directory, const QByteArray& name, const struct stat& expected)
{
    struct stat actual = {};
    return ::fstatat(directory, name.constData(), &actual, AT_SYMLINK_NOFOLLOW) == 0 && S_ISREG(actual.st_mode) &&
           actual.st_dev == expected.st_dev && actual.st_ino == expected.st_ino && actual.st_size == expected.st_size &&
           actual.st_mtime == expected.st_mtime;
}

QString replaceArtifact(const Catalog& catalog, int destination, const QByteArray& stage, const Source& source, QString& backupPath)
{
    const auto current = fingerprint(destination, source.filename);
    if (!current || current->sha512 != source.sha512) {
        return tr("The selected file changed during the download. Check its version again.");
    }

    Directory root;
    root.descriptor = openFile(QFile::encodeName(catalog.instanceRoot).constData(), g_directoryFlags);
    if (root.descriptor == -1) {
        return tr("Could not open the instance backup location.");
    }
    constexpr auto backupFolder = ".sheep-resource-backups";
    if (::mkdirat(root.descriptor, backupFolder, 0700) == -1 && errno != EEXIST) {
        return tr("Could not create an instance-local backup folder.");
    }
    Directory backup;
    backup.descriptor = openFileAt(root.descriptor, backupFolder, g_directoryFlags);
    if (backup.descriptor == -1) {
        return tr("The instance backup location is not a regular folder.");
    }

    const auto name = QFile::encodeName(source.filename);
    const auto backupName = QFile::encodeName(QUuid::createUuid().toString(QUuid::Id128) + "-" + source.filename.left(64));
    if (::linkat(destination, name.constData(), backup.descriptor, backupName.constData(), 0) == -1) {
        return tr("Could not preserve the previous file. The replacement was canceled.");
    }
    if (!sameFileAt(backup.descriptor, backupName, current->info) || !sameFileAt(destination, name, current->info)) {
        ::unlinkat(backup.descriptor, backupName.constData(), 0);
        return tr("The selected file changed while creating its backup.");
    }

    backupPath = QString::fromLatin1(backupFolder) + "/" + QFile::decodeName(backupName);
    if (::renameat(destination, stage.constData(), destination, name.constData()) == -1) {
        if (sameFileAt(destination, name, current->info)) {
            ::unlinkat(backup.descriptor, backupName.constData(), 0);
            return tr("Could not replace the selected file. The original is unchanged.");
        }
        return tr("Could not replace the selected file. The previous version is in %1.").arg(backupPath);
    }
    return {};
}

QString publishArtifact(const Catalog& catalog,
                        const QString& temporary,
                        const QString& filename,
                        const std::optional<Source>& replacement,
                        QString& backupPath,
                        struct stat* published = nullptr)
{
    Directory destination;
    if (!openDestination(catalog, destination, !replacement.has_value())) {
        return tr("The content folder must be a regular directory inside the instance.");
    }

    const auto encodedName = QFile::encodeName(filename);
    const auto disabledName = encodedName + ".disabled";
    struct stat info = {};
    if (!replacement && (::fstatat(destination.descriptor, encodedName.constData(), &info, AT_SYMLINK_NOFOLLOW) == 0 ||
                         ::fstatat(destination.descriptor, disabledName.constData(), &info, AT_SYMLINK_NOFOLLOW) == 0)) {
        return tr("A file with this name is already present in the instance.");
    }

    QFile source(temporary);
    if (!source.open(QIODevice::ReadOnly)) {
        return tr("The verified download could not be opened.");
    }
    const auto stage = QFile::encodeName(QString(".sheep-download-%1.part").arg(QUuid::createUuid().toString(QUuid::Id128)));
    const int fd = openFileAt(destination.descriptor, stage.constData(), O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC, 0600);
    if (fd == -1) {
        return tr("Could not stage the downloaded file in the instance.");
    }

    QFile output;
    if (!output.open(fd, QIODevice::WriteOnly, QFileDevice::AutoCloseHandle)) {
        ::close(fd);
        ::unlinkat(destination.descriptor, stage.constData(), 0);
        return tr("Could not open the staged file.");
    }

    bool copied = true;
    while (!source.atEnd()) {
        const auto chunk = source.read(256LL * 1024);
        if (chunk.isEmpty() || output.write(chunk) != chunk.size()) {
            copied = false;
            break;
        }
    }
    copied = copied && output.flush();
    output.close();
    if (replacement) {
        const auto error = copied ? replaceArtifact(catalog, destination.descriptor, stage, *replacement, backupPath)
                                  : tr("Could not stage the replacement.");
        ::unlinkat(destination.descriptor, stage.constData(), 0);
        return error;
    }
    if (copied && published) {
        copied = ::fstatat(destination.descriptor, stage.constData(), published, AT_SYMLINK_NOFOLLOW) == 0;
    }
    const int installed =
        copied ? ::linkat(destination.descriptor, stage.constData(), destination.descriptor, encodedName.constData(), 0) : -1;
    const int installError = errno;
    ::unlinkat(destination.descriptor, stage.constData(), 0);
    if (installed == 0) {
        return {};
    }
    return copied && installError == EEXIST ? tr("A file with this name is already present in the instance.")
                                            : tr("Could not add the verified file to the instance.");
}

class ArtifactSink final : public Net::FileSink {
   public:
    using FileSink::FileSink;

    InitResult init(QNetworkRequest& request) override
    {
        if (!artifactUrl(request.url())) {
            return std::unexpected(tr("The download redirected away from the Modrinth CDN."));
        }
        m_bytes = 0;
        return FileSink::init(request);
    }

    Result<> write(const QByteArray& data) override
    {
        if (data.size() > g_maxArtifactBytes - m_bytes) {
            return std::unexpected(tr("The download is larger than 256 MiB."));
        }
        m_bytes += data.size();
        return FileSink::write(data);
    }

   private:
    qsizetype m_bytes = 0;
};

// Write Prism's Packwiz metadata only after the complete install succeeds.
// Format it in our private staging directory, then publish through the same
// no-follow directory handles used for the verified downloads.
bool saveModIndex(const Catalog& catalog, const QDir& staging, const PlannedResource& resource, const QString& filename)
{
    Directory folder;
    if (!openDestination(catalog, folder, false) ||
        (!catalog.rootIndex && ::mkdirat(folder.descriptor, ".index", 0700) != 0 && errno != EEXIST)) {
        return false;
    }
    Directory index;
    index.descriptor = openFileAt(folder.descriptor, catalog.rootIndex ? "." : ".index", g_directoryFlags);
    if (index.descriptor < 0) {
        return false;
    }
    auto version = resource.version;
    version.fileName = enabledName(filename);
    auto pack = *resource.pack;
    const bool existingIndex = catalog.updating && !catalog.indexFile.isEmpty() && catalog.updateProject == pack.addonId.toString();
    if (existingIndex) {
        pack.slug = catalog.indexFile.chopped(8);
    }
    // Keep existing indexes addressable, but use Prism's project slug for new installs.
    const auto legacy =
        "sheep-" + QString::fromLatin1(QCryptographicHash::hash(version.fileName.toUtf8(), QCryptographicHash::Sha256).toHex());
    if (!validId(pack.slug)) {
        return false;
    }
    bool locked = false;
    for (const auto& key : { pack.slug, legacy }) {
        const auto path = QFile::encodeName(key + ".pw.toml");
        const auto existing = openFileAt(index.descriptor, path.constData(), O_RDONLY | O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC);
        if (existing < 0) {
            if (errno == ENOENT && !existingIndex) {
                continue;
            }
            return false;
        }
        QFile file;
        if (!file.open(existing, QIODevice::ReadOnly, QFileDevice::AutoCloseHandle)) {
            ::close(existing);
            return false;
        }
        struct stat info = {};
        if ((::fstat(existing, &info) != 0) || !S_ISREG(info.st_mode) || info.st_nlink != 1 || info.st_size > 1024LL * 1024) {
            return false;
        }
        const auto metadata = Packwiz::V1::parseModIndex(file.read(info.st_size), key);
        if (!metadata.isValid() || metadata.provider != pack.provider || metadata.projectId != pack.addonId ||
            (metadata.filename != version.fileName && metadata.filename != filename)) {
            return false;
        }
        pack.slug = key;
        locked = metadata.lockUpdate;
        break;
    }
    const auto name = pack.slug + ".pw.toml";
    const auto task = makeShared<LocalResourceUpdateTask>(staging, std::move(pack), std::move(version), locked);
    task->start();
    if (!task->wasSuccessful()) {
        return false;
    }
    QFile source(staging.filePath(name));
    if (!source.open(QIODevice::ReadOnly)) {
        return false;
    }
    const auto bytes = source.readAll();
    if (bytes.isEmpty() || bytes.size() != source.size()) {
        return false;
    }
    const auto temporary = QUuid::createUuid().toByteArray(QUuid::Id128);
    const auto fd = openFileAt(index.descriptor, temporary.constData(), O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC | O_WRONLY, 0600);
    if (fd < 0) {
        return false;
    }
    const bool written = ::write(fd, bytes.constData(), bytes.size()) == bytes.size();
    if (::close(fd) == 0 && written &&
        ::renameat(index.descriptor, temporary.constData(), index.descriptor, QFile::encodeName(name).constData()) == 0) {
        return true;
    }
    ::unlinkat(index.descriptor, temporary.constData(), 0);
    return false;
}

void downloadInstallPlan(const Catalog& catalog,
                         const QList<PlannedResource>& selected,
                         const InstallPlan& plan,
                         const QObject* context,
                         Reply reply,
                         std::optional<Source> replacement)
{
    auto temporary = std::make_shared<QTemporaryDir>();
    if (!temporary->isValid()) {
        reply({}, tr("Could not create temporary storage for the download."));
        return;
    }

    const auto filename = replacement ? replacement->filename : selected.first().version.fileName;
    if (replacement &&
        QFileInfo(enabledName(filename)).suffix().compare(QFileInfo(selected.first().version.fileName).suffix(), Qt::CaseInsensitive) !=
            0) {
        reply({}, tr("The chosen file has a different extension and cannot replace this file safely."));
        return;
    }

    struct Artifact {
        QString filename;
        QString temporaryPath;
        PlannedResource resource;
        struct stat published = {};
    };
    QList<Artifact> artifacts;
    auto task = makeShared<NetJob>(tr("Downloading from Modrinth"), APPLICATION->network());
    task->setAskRetry(false);
    const auto add = [&](const PlannedResource& resource, const QString& name) {
        const auto path = temporary->filePath(QString::number(artifacts.size()));
        const auto request =
            ResourceDownloadTask::makeDownloadRequest(resource.version, path, std::nullopt, std::make_unique<ArtifactSink>(path));
        task->addNetAction(request);
        artifacts.append(Artifact{ .filename = name, .temporaryPath = path, .resource = resource });
    };
    for (const auto& dependency : plan.dependencies) {
        add(dependency, dependency.version.fileName);
    }
    for (const auto& item : selected) {
        add(item, replacement ? filename : item.version.fileName);
    }

    const auto count = selected.size();
    QObject::connect(
        task.get(), &Task::finished, context,
        [task, temporary, artifacts = std::move(artifacts), catalog, filename, count, replacement = std::move(replacement),
         reply = std::move(reply)] mutable {
            if (!task->wasSuccessful()) {
                const auto reason = task->failReason();
                reply({}, reason.isEmpty() ? tr("The Modrinth download did not complete.") : reason);
                return;
            }
            if (catalog.updateStillValid && !catalog.updateStillValid()) {
                reply({}, tr("The update metadata changed during download. Check for updates again."));
                return;
            }
            QString backup;
            qsizetype installed = 0;
            for (; installed < artifacts.size(); ++installed) {
                auto& item = artifacts[installed];
                const bool selectedFile = installed == artifacts.size() - 1;
                const auto error = publishArtifact(catalog, item.temporaryPath, item.filename, selectedFile ? replacement : std::nullopt,
                                                   backup, &item.published);
                if (error.isEmpty()) {
                    continue;
                }
                QStringList remaining;
                Directory folder;
                const bool opened = openDestination(catalog, folder, false);
                for (qsizetype i = 0; i < installed; ++i) {
                    const auto& published = artifacts[i];
                    const auto name = QFile::encodeName(published.filename);
                    if (!opened || !sameFileAt(folder.descriptor, name, published.published) ||
                        ::unlinkat(folder.descriptor, name.constData(), 0) != 0) {
                        remaining.append(published.filename);
                    }
                }
                auto message = tr("Could not install %1. %2").arg(item.filename, error);
                if (!remaining.isEmpty()) {
                    message += tr(" Check these dependency files in the instance: %1").arg(remaining.join(", "));
                }
                reply({}, message);
                return;
            }
            QJsonObject result{
                { "filename", filename },
                { "installedProjects", count },
                { "installedDependencies", artifacts.size() - count },
            };
            if ((catalog.updating || catalog.type == ModPlatform::ResourceType::Mod) &&
                !APPLICATION->settings()->get("ModMetadataDisabled").toBool()) {
                for (const auto& artifact : std::as_const(artifacts)) {
                    if (!saveModIndex(catalog, QDir(temporary->path()), artifact.resource, artifact.filename)) {
                        result.insert("metadataWarning", true);
                    }
                }
            }
            if (!backup.isEmpty()) {
                result.insert("backupPath", backup);
            }
            reply(result, {});
        },
        Qt::SingleShotConnection);
    task->start();
}

void fetchInstallPlan(const Catalog& catalog,
                      const QString& project,
                      const QString& selected,
                      bool preview,
                      const QJsonObject& confirmedPlan,
                      QObject* context,
                      Reply reply,
                      std::optional<Source> replacement = {})
{
    const QPointer guardedContext(context);
    fetchVersions(
        catalog, project, context,
        [catalog, selected, preview, confirmedPlan, guardedContext, replacement = std::move(replacement), reply = std::move(reply)](
            ModPlatform::IndexedPack::Ptr pack, const QList<ModPlatform::IndexedVersion>& versions, const QString& error) mutable {
            if (!error.isEmpty()) {
                reply({}, error);
                return;
            }
            const auto match = std::ranges::find_if(versions, [&](const ModPlatform::IndexedVersion& item) {
                return item.fileId.toString() == selected && InstanceDownloadPolicy::allowedRelease(catalog.releaseTypes, item);
            });
            if (match == versions.cend()) {
                reply({}, tr("That file version is unavailable for this instance and its update channels."));
                return;
            }
            const auto required = requiredDependencies(*match);
            const PlannedResource selectedResource{ std::move(pack), *match };
            auto complete = [catalog, selectedResource, preview, confirmedPlan, guardedContext, replacement = std::move(replacement),
                             reply = std::move(reply)](const InstallPlan& plan, const QString& failure) mutable {
                const auto& version = selectedResource.version;
                if (!failure.isEmpty()) {
                    reply({}, failure);
                    return;
                }
                const auto fileKey = [](const QString& filename) {
                    return enabledName(filename).toCaseFolded().normalized(QString::NormalizationForm_C);
                };
                QSet<QString> names{ fileKey(replacement ? replacement->filename : version.fileName) };
                for (const auto& item : plan.dependencies) {
                    const auto key = fileKey(item.version.fileName);
                    if (names.contains(key)) {
                        reply({}, tr("The selected version and its dependencies contain conflicting filenames."));
                        return;
                    }
                    names.insert(key);
                }
                auto currentPlan = plan.toJson();
                const auto destination = QJsonDocument(QJsonArray{
                                                           static_cast<int>(catalog.type),
                                                           catalog.instanceRoot,
                                                           catalog.destination,
                                                           catalog.worldIdentity,
                                                       })
                                             .toJson(QJsonDocument::Compact);
                currentPlan.insert("destination",
                                   QString::fromLatin1(QCryptographicHash::hash(destination, QCryptographicHash::Sha256).toHex()));
                currentPlan.insert("selectedHash", version.hash);
                currentPlan.insert("selectedFilename", replacement ? replacement->filename : version.fileName);
                currentPlan.insert("selectedVersionId", version.fileId.toString());
                if (preview) {
                    reply(currentPlan, {});
                } else if ((replacement || !plan.dependencies.isEmpty() || !plan.satisfiedDependencies.isEmpty() ||
                            !plan.manualDependencies.isEmpty() || !confirmedPlan.isEmpty()) &&
                           confirmedPlan != currentPlan) {
                    reply({}, tr("Review the installation plan again. The files or dependency settings have changed."));
                } else if (guardedContext) {
                    downloadInstallPlan(catalog, { selectedResource }, plan, guardedContext.data(), std::move(reply),
                                        std::move(replacement));
                }
            };
            if (required.isEmpty() || !catalog.automaticDependencies) {
                auto manual = required;
                while (manual.size() > 20) {
                    manual.removeLast();
                }
                complete(InstallPlan{ .manualDependencies = std::move(manual), .manualCount = required.size() }, {});
                return;
            }
            if (!guardedContext) {
                return;
            }
            auto hashes = installedHashes(catalog);
            if (!hashes) {
                complete({}, hashes.error());
                return;
            }
            resolveDependencies(catalog, QList{ std::make_shared<PlannedResource>(selectedResource) }, std::move(*hashes),
                                guardedContext.data(), std::move(complete));
        });
}

using QueueEntries = QList<std::pair<QString, QString>>;

void fetchQueueEntries(const Catalog& catalog, QueueEntries pending, QList<PlannedResource> selected, QObject* context, auto complete)
{
    if (pending.isEmpty()) {
        complete(std::move(selected), {});
        return;
    }
    const auto [projectId, versionId] = pending.takeFirst();
    const QPointer guard(context);
    fetchVersions(
        catalog, projectId, context,
        [catalog, pending = std::move(pending), selected = std::move(selected), versionId, guard, complete = std::move(complete)](
            ModPlatform::IndexedPack::Ptr pack, const QList<ModPlatform::IndexedVersion>& versions, const QString& error) mutable {
            if (!error.isEmpty()) {
                complete({}, error);
                return;
            }
            const auto match = std::ranges::find_if(versions, [&](const ModPlatform::IndexedVersion& version) {
                return version.fileId.toString() == versionId && InstanceDownloadPolicy::allowedRelease(catalog.releaseTypes, version);
            });
            if (match == versions.cend()) {
                complete({}, tr("A queued version is unavailable for this instance and its update channels."));
                return;
            }
            if (guard) {
                selected.append(PlannedResource(std::move(pack), *match));
                fetchQueueEntries(catalog, std::move(pending), std::move(selected), guard.data(), std::move(complete));
            }
        });
}

void finishQueueReview(const Catalog& catalog,
                       const QList<PlannedResource>& selected,
                       QJsonArray optionalChoices,
                       bool preview,
                       QJsonObject confirmedPlan,
                       const QPointer<QObject>& guard,
                       Reply reply)
{
    auto finish = [catalog, selected, optionalChoices = std::move(optionalChoices), preview, confirmedPlan = std::move(confirmedPlan),
                   guard, reply = std::move(reply)](const InstallPlan& plan, const QString& failure) mutable {
        if (!failure.isEmpty()) {
            reply({}, failure);
            return;
        }
        QSet<QString> filenames;
        for (const auto& resource : selected + plan.dependencies) {
            const auto key = resource.version.fileName.toCaseFolded().normalized(QString::NormalizationForm_C);
            if (filenames.contains(key)) {
                reply({}, tr("Queued files contain conflicting filenames."));
                return;
            }
            filenames.insert(key);
        }
        QJsonArray resources;
        for (const auto& item : selected) {
            const auto& version = item.version;
            resources.append(QJsonObject{
                { "projectId", item.pack->addonId.toString() },
                { "versionId", version.fileId.toString() },
                { "requiredBy", QJsonArray::fromStringList(plan.requiredBy.value(item.pack->addonId.toString())) },
                { "name", planName(item.pack->name) },
                { "filename", version.fileName },
                { "hash", version.hash },
                { "hashType", version.hashType },
            });
        }
        auto current = plan.toJson();
        const auto destination = QJsonDocument(QJsonArray{
                                                   static_cast<int>(catalog.type),
                                                   catalog.instanceRoot,
                                                   catalog.destination,
                                                   catalog.worldIdentity,
                                               })
                                     .toJson(QJsonDocument::Compact);
        current.insert("destination", QString::fromLatin1(QCryptographicHash::hash(destination, QCryptographicHash::Sha256).toHex()));
        current.insert("queued", resources);
        QSet<QString> required;
        for (const auto& dependency : plan.dependencies) {
            required.insert(dependency.pack->addonId.toString());
        }
        for (const auto& dependency : plan.satisfiedDependencies) {
            required.insert(dependency.toObject().value("projectId").toString());
        }
        QJsonArray choices;
        for (const auto& choice : optionalChoices) {
            if (!required.contains(choice.toObject().value("projectId").toString())) {
                choices.append(choice);
            }
        }
        current.insert("optionalChoices", choices);
        if (preview) {
            reply(current, {});
        } else if (confirmedPlan != current) {
            reply({}, tr("Review the installation plan again. The files or dependency settings have changed."));
        } else if (guard) {
            downloadInstallPlan(catalog, selected, plan, guard.data(), std::move(reply), {});
        }
    };

    bool hasRequired = false;
    InstallPlan plan;
    for (const auto& item : selected) {
        const auto required = requiredDependencies(item.version);
        hasRequired |= !required.isEmpty();
        if (!catalog.automaticDependencies) {
            plan.manualCount += required.size();
            for (const auto& dependency : required) {
                if (plan.manualDependencies.size() >= 20) {
                    break;
                }
                plan.manualDependencies.append(dependency);
            }
        }
    }
    if (!hasRequired || !catalog.automaticDependencies) {
        finish(plan, {});
        return;
    }
    if (!guard) {
        return;
    }
    auto hashes = installedHashes(catalog);
    if (!hashes) {
        finish({}, hashes.error());
        return;
    }
    QList<std::shared_ptr<PlannedResource>> dependencyRoots;
    dependencyRoots.reserve(selected.size());
    for (const auto& item : selected) {
        dependencyRoots.append(std::make_shared<PlannedResource>(item));
    }
    resolveDependencies(catalog, std::move(dependencyRoots), std::move(*hashes), guard.data(), std::move(finish));
}

struct OptionalLookup {
    QueueEntries pending;
    QSet<QString> chosen;
    QList<PlannedResource> selected;
    QJsonArray options;
    InstanceDownloadPolicy::InstalledHashes installed;
};

void resolveOptional(const Catalog& catalog, OptionalLookup state, const QPointer<QObject>& guard, auto complete)
{
    if (state.pending.isEmpty()) {
        if (!state.chosen.isEmpty()) {
            complete({}, {}, tr("An optional dependency is no longer available. Review the queue again."));
        } else {
            complete(std::move(state.selected), std::move(state.options), {});
        }
        return;
    }
    if (!guard) {
        return;
    }
    const auto [project, pin] = state.pending.takeFirst();
    fetchVersions(
        catalog, project, guard.data(),
        [catalog, state = std::move(state), project, pin, guard, complete = std::move(complete)](
            ModPlatform::IndexedPack::Ptr pack, const QList<ModPlatform::IndexedVersion>& versions, const QString& error) mutable {
            if (!error.isEmpty()) {
                if (state.chosen.contains(project)) {
                    complete({}, {}, error);
                    return;
                }
            } else {
                const auto match = std::ranges::find_if(versions, [&](const ModPlatform::IndexedVersion& version) {
                    return (pin.isEmpty() || version.fileId.toString() == pin) &&
                           InstanceDownloadPolicy::allowedRelease(catalog.releaseTypes, version);
                });
                const bool present = std::ranges::any_of(versions, [&](const ModPlatform::IndexedVersion& version) {
                    const auto hash = version.hash.toLower();
                    return state.installed.enabled.contains(hash) || state.installed.disabled.contains(hash);
                });
                if (!present && match != versions.cend() && pack->addonId.toString() == project) {
                    state.options.append(QJsonObject{
                        { "projectId", project },
                        { "name", planName(pack->name) },
                        { "filename", match->fileName },
                    });
                    if (state.chosen.remove(project)) {
                        state.selected.append(PlannedResource(std::move(pack), *match));
                    }
                }
            }
            resolveOptional(catalog, std::move(state), guard, std::move(complete));
        });
}

void reviewQueue(const Catalog& catalog,
                 QueueEntries queue,
                 QSet<QString> optional,
                 bool preview,
                 QJsonObject confirmedPlan,
                 QObject* context,
                 Reply reply)
{
    const QPointer guard(context);
    fetchQueueEntries(catalog, std::move(queue), {}, context,
                      [catalog, optional = std::move(optional), preview, confirmedPlan = std::move(confirmedPlan), guard,
                       reply = std::move(reply)](QList<PlannedResource> selected, const QString& error) mutable {
                          if (!error.isEmpty()) {
                              reply({}, error);
                              return;
                          }
                          QSet<QString> roots;
                          for (const auto& resource : selected) {
                              roots.insert(resource.pack->addonId.toString());
                          }
                          QMap<QString, QString> candidates;
                          QSet<QString> conflicts;
                          if (catalog.type == ModPlatform::ResourceType::Mod) {
                              for (const auto& resource : selected) {
                                  for (const auto& dependency : resource.version.dependencies) {
                                      const auto id = dependency.addonId.toString();
                                      const auto pin = dependency.version;
                                      if (dependency.type == ModPlatform::DependencyType::REQUIRED) {
                                          conflicts.insert(id);
                                      }
                                      if (dependency.type != ModPlatform::DependencyType::OPTIONAL || !validId(id) || roots.contains(id) ||
                                          (!pin.isEmpty() && !validId(pin))) {
                                          continue;
                                      }
                                      if (!pin.isEmpty() && !candidates.value(id).isEmpty() && candidates.value(id) != pin) {
                                          conflicts.insert(id);
                                      } else if (!candidates.contains(id) || !pin.isEmpty()) {
                                          candidates.insert(id, pin);
                                      }
                                  }
                              }
                          }
                          QueueEntries pending;
                          for (auto it = candidates.cbegin(); it != candidates.cend() && pending.size() < 12; ++it) {
                              if (!conflicts.contains(it.key())) {
                                  pending.append({ it.key(), it.value() });
                              }
                          }
                          InstanceDownloadPolicy::InstalledHashes installed;
                          if (!pending.isEmpty()) {
                              auto hashes = installedHashes(catalog);
                              if (!hashes) {
                                  reply({}, hashes.error());
                                  return;
                              }
                              installed = std::move(*hashes);
                          }
                          resolveOptional(catalog,
                                          OptionalLookup{
                                              .pending = std::move(pending),
                                              .chosen = std::move(optional),
                                              .selected = std::move(selected),
                                              .options = {},
                                              .installed = std::move(installed),
                                          },
                                          guard,
                                          [catalog, preview, confirmedPlan = std::move(confirmedPlan), guard, reply = std::move(reply)](
                                              const QList<PlannedResource>& resolved, QJsonArray choices, const QString& failure) mutable {
                                              if (!failure.isEmpty()) {
                                                  reply({}, failure);
                                                  return;
                                              }
                                              finishQueueReview(catalog, resolved, std::move(choices), preview, std::move(confirmedPlan),
                                                                guard, std::move(reply));
                                          });
                      });
}

void findResourceUpdate(const Catalog& catalog,
                        const QString& filename,
                        const QString& sha512,
                        const ModPlatform::IndexedVersion& current,
                        QObject* context,
                        Reply reply)
{
    const auto project = current.addonId.toString();
    const auto currentId = current.fileId.toString();
    fetchVersions(
        catalog, project, context,
        [catalog, filename, sha512, currentId, currentDate = current.date, currentName = current.version, reply = std::move(reply)](
            const ModPlatform::IndexedPack::Ptr& pack, const QList<ModPlatform::IndexedVersion>& versions, const QString& error) mutable {
            if (!error.isEmpty()) {
                reply({}, error);
                return;
            }

            const auto match = std::ranges::find_if(versions, [&](const ModPlatform::IndexedVersion& item) {
                return item.isPreferred && InstanceDownloadPolicy::allowedRelease(catalog.releaseTypes, item) &&
                       QFileInfo(enabledName(filename)).suffix().compare(QFileInfo(item.fileName).suffix(), Qt::CaseInsensitive) == 0;
            });
            if (match == versions.cend()) {
                reply({}, tr("No compatible version matches the selected update channels."));
                return;
            }
            const auto installedAt = QDateTime::fromString(currentDate, Qt::ISODateWithMs);
            const auto publishedAt = QDateTime::fromString(match->date, Qt::ISODateWithMs);
            if (!installedAt.isValid() || !publishedAt.isValid()) {
                reply({}, tr("Could not compare Modrinth release dates."));
                return;
            }
            if (publishedAt <= installedAt || match->fileId.toString() == currentId ||
                (match->hashType == "sha512" && match->hash == sha512)) {
                reply({ { "status", "current" } }, {});
                return;
            }
            auto changelog = match->changelog.left(4096);
            if (!changelog.isEmpty() && changelog.at(changelog.size() - 1).isHighSurrogate()) {
                changelog.chop(1);
            }
            reply(
                {
                    { "status", "available" },
                    { "updateLocked", catalog.updateLocked },
                    { "projectId", pack->addonId.toString() },
                    { "versionId", match->fileId.toString() },
                    { "name", planName(pack->name) },
                    { "currentVersion", planName(currentName) },
                    { "newVersion", planName(match->version) },
                    { "releaseType", match->versionType.toModrinth() },
                    { "changelog", changelog },
                    { "source", QJsonObject{ { "filename", filename }, { "sha512", sha512 } } },
                },
                {});
        },
        true);
}

}  // namespace

void instanceDownloads(MinecraftInstance* instance, const QJsonObject& params, QObject* context, Reply reply)
{
    if (params.contains("provider") && params.value("provider") != "modrinth") {
        const auto source = params.value("provider").toString();
        reply({}, source == "curseforge" || source == "flame" ? tr("CurseForge is not available in Sheep Launcher yet.")
                                                              : tr("Unknown download source."));
        return;
    }
    const auto type = sectionType(params.value("section").toString());
    if (!instance || type == ModPlatform::ResourceType::Unknown) {
        reply({}, tr("Choose a supported instance content type."));
        return;
    }
    const auto action = params.value("action");
    const auto queue = params.value("queue");
    const bool bulk = !queue.isUndefined();
    const bool install = action == "install" || action == "replace" || action == "installQueue";
    const auto fileId = params.value("fileId");
    const auto source = params.value("source");
    const auto verification = params.value("verifyDependencies");
    const bool verify = !verification.isUndefined();
    const bool identify = !fileId.isUndefined();
    const auto project = params.value("projectId");
    const auto version = params.value("versionId");
    const bool preview = action.isUndefined() && (!version.isUndefined() || bulk);
    const bool replace = action == "replace" || (preview && source.isObject());
    const auto confirmedPlan = params.value("confirmedPlan");
    const bool selecting = install || preview;
    const auto updateCheck = params.value("updateCheck");
    const auto checkLocked = params.value("checkLockedAvailability");
    const auto channel = params.value("updateChannel");
    const bool checkingUpdates = updateCheck.toBool();
    const bool updating = checkingUpdates || !channel.isUndefined();
    if ((!updateCheck.isUndefined() && (!updateCheck.isBool() || !identify)) ||
        (!checkLocked.isUndefined() && (!checkLocked.isBool() || !checkingUpdates || type != ModPlatform::ResourceType::Mod)) ||
        (updating && (verify || bulk || !channel.isString() || (!checkingUpdates && !replace)))) {
        reply({}, tr("Invalid resource update request."));
        return;
    }
    if ((verify && (!verification.isArray() || verification.toArray().size() > 1024 || type != ModPlatform::ResourceType::Mod ||
                    !action.isUndefined() || bulk || identify || !project.isUndefined() || !version.isUndefined() ||
                    !source.isUndefined() || params.contains("query") || params.contains("offset"))) ||
        (!bulk && params.contains("optionalProjects")) || params.contains("acknowledgeDependencies") ||
        (!action.isUndefined() && !install) || (!project.isUndefined() && !validId(project.toString())) ||
        (!confirmedPlan.isUndefined() && (!install || !confirmedPlan.isObject())) ||
        (bulk && (!project.isUndefined() || !version.isUndefined() || identify || !source.isUndefined() ||
                  (install && (action != "installQueue" || !confirmedPlan.isObject())))) ||
        (!bulk && (action == "installQueue" || (selecting && (!validId(project.toString()) || !validId(version.toString()))))) ||
        (replace ? !source.isObject() : !source.isUndefined()) ||
        (identify && (selecting || !project.isUndefined() || !artifactName(enabledName(fileId.toString()), type)))) {
        reply({}, tr("Invalid Modrinth project or version request."));
        return;
    }

    Catalog catalog;
    catalog.type = type;
    auto* settings = APPLICATION->settings();
    const auto configuredReleases =
        ModPlatform::IndexedVersionType::fromStringList(Json::toStringList(settings->get("ModUpdateReleaseTypes").toString()));
    catalog.releaseTypes.assign(configuredReleases.begin(), configuredReleases.end());
    if (updating) {
        if (settings->get("ModMetadataDisabled").toBool()) {
            reply({}, tr("Resource updates are unavailable when metadata is disabled."));
            return;
        }
        const auto preset = channel.toString();
        if (preset == "release") {
            catalog.releaseTypes = { ModPlatform::IndexedVersionType::Release };
        } else if (preset == "beta") {
            catalog.releaseTypes = { ModPlatform::IndexedVersionType::Release, ModPlatform::IndexedVersionType::Beta };
        } else if (preset == "alpha") {
            catalog.releaseTypes = {
                ModPlatform::IndexedVersionType::Release,
                ModPlatform::IndexedVersionType::Beta,
                ModPlatform::IndexedVersionType::Alpha,
            };
        } else if (preset != "configured") {
            reply({}, tr("Choose a supported update channel."));
            return;
        }
    }
    catalog.automaticDependencies = type == ModPlatform::ResourceType::Mod && !settings->get("ModDependenciesDisabled").toBool();
    auto* profile = instance->getPackProfile();
    catalog.gameVersion = profile->storedComponentVersion("net.minecraft");
    static const QRegularExpression s_versionPattern(QStringLiteral("\\A[A-Za-z0-9][A-Za-z0-9_. -]{0,63}\\z"));
    if (!s_versionPattern.match(catalog.gameVersion).hasMatch()) {
        reply({}, tr("The instance does not have a supported Minecraft version."));
        return;
    }
    if (type == ModPlatform::ResourceType::TexturePack && Version(catalog.gameVersion) > Version("1.6")) {
        reply({}, tr("Use Resource Packs for this Minecraft version."));
        return;
    }
    if (type == ModPlatform::ResourceType::Mod) {
        for (const auto loader : profile->getSupportedModLoadersOrOverride()) {
            if (provider().supportsModLoader(loader) && loader != ModLoaderType::DataPack) {
                catalog.loaders.insert(loader);
            }
        }
        if (catalog.loaders.isEmpty() && checkingUpdates) {
            reply({}, tr("Select a supported mod loader before checking for mod updates."));
            return;
        }
        if (!identify && !verify && !selecting && project.isUndefined() && profile->getModLoaders().isEmpty()) {
            reply({ { "projects", QJsonArray{} }, { "missingLoader", true } }, {});
            return;
        }
        if (catalog.loaders.isEmpty() && !identify) {
            reply({}, tr("Select a supported mod loader before browsing Modrinth mods."));
            return;
        }
    }
    if (updating && type == ModPlatform::ResourceType::DataPack) {
        catalog.loaders = { ModLoaderType::DataPack };
    }
    catalog.instanceRoot = QFileInfo(instance->instanceRoot()).canonicalFilePath();
    catalog.destination = destinationFor(instance, type);
    const auto world = params.value("world");
    if (!world.isUndefined()) {
        const auto name = world.toString();
        if (type != ModPlatform::ResourceType::DataPack || name.isEmpty() || name.startsWith(u'.') || name.toUtf8().size() > 255 ||
            name.contains(u'/') || name.contains(u'\\') || name.contains(QChar::Null)) {
            reply({}, tr("Choose a valid world for these data packs."));
            return;
        }
        catalog.destination = QDir(instance->gameRoot()).filePath("saves/" + name + "/datapacks");
        catalog.worldDestination = true;
        catalog.worldIdentity = params.value("worldIdentity").toString();
    }
    if (type == ModPlatform::ResourceType::DataPack && catalog.destination.isEmpty()) {
        reply({}, tr("Enable the instance-wide data pack folder before browsing Modrinth data packs."));
        return;
    }
    if (selecting && destinationParts(catalog).isEmpty()) {
        reply({}, tr("Select an instance-owned content folder before installing."));
        return;
    }

    if (verify) {
        if (!catalog.automaticDependencies || settings->get("ModMetadataDisabled").toBool()) {
            reply({}, tr("Enable mod metadata and dependency checks before verifying mods."));
            return;
        }
        if (destinationParts(catalog).isEmpty()) {
            reply({}, tr("Select an instance-owned mods folder before checking dependencies."));
            return;
        }
        verifyInstalledDependencies(catalog, verification.toArray(), context, std::move(reply));
        return;
    }

    if (bulk) {
        if (!queue.isArray() || queue.toArray().isEmpty() || queue.toArray().size() > 12) {
            reply({}, tr("Choose up to 12 projects for the download queue."));
            return;
        }
        QueueEntries entries;
        QSet<QString> seen;
        for (const auto& row : queue.toArray()) {
            const auto object = row.toObject();
            const auto id = object.value("projectId").toString();
            const auto file = object.value("versionId").toString();
            if (!validId(id) || !validId(file) || seen.contains(id.toCaseFolded())) {
                reply({}, tr("Choose one version per queued Modrinth project."));
                return;
            }
            seen.insert(id.toCaseFolded());
            entries.append({ id, file });
        }
        QSet<QString> chosen;
        const auto optional = params.value("optionalProjects");
        if ((!optional.isUndefined() && !optional.isArray()) || optional.toArray().size() > 12) {
            reply({}, tr("Choose up to 12 optional dependencies."));
            return;
        }
        for (const auto& id : optional.toArray()) {
            if (!validId(id.toString())) {
                reply({}, tr("An optional dependency has an invalid project ID."));
                return;
            }
            chosen.insert(id.toString());
        }
        reviewQueue(catalog, std::move(entries), std::move(chosen), preview, confirmedPlan.toObject(), context, std::move(reply));
        return;
    }

    if (identify || replace) {
        const auto sourceObject = source.toObject();
        const auto filename = identify ? fileId.toString() : sourceObject.value("filename").toString();
        const auto expected = sourceObject.value("sha512").toString();
        if (updating) {
            QString failure;
            QJsonObject listParams{ { "section", params.value("section") }, { "updateTarget", filename } };
            if (!world.isUndefined()) {
                listParams.insert("world", world);
            }
            const auto resource = instanceContent(instance, listParams, failure);
            if (!failure.isEmpty() || resource.isEmpty()) {
                reply({}, failure.isEmpty() ? tr("The installed resource is unavailable.") : failure);
                return;
            }
            catalog.updateLocked = resource.value("updateLocked").toBool();
            if (catalog.updateLocked && !checkLocked.toBool()) {
                if (checkingUpdates) {
                    reply({ { "status", "locked" } }, {});
                    return;
                }
                reply({}, tr("Updates are locked for this resource."));
                return;
            }
            if (resource.value("curseforge").toBool()) {
                reply({}, tr("This file uses CurseForge metadata. CurseForge updates are unavailable."));
                return;
            }
            catalog.updateProject = resource.value("projectId").toString();
            catalog.updating = true;
            catalog.updateStillValid = [target = QPointer<MinecraftInstance>(instance), listParams, resource] {
                QString error;
                return target && instanceContent(target.data(), listParams, error) == resource && error.isEmpty();
            };
            catalog.indexFile = resource.value("indexFile").toString();
            catalog.rootIndex = resource.value("rootIndex").toBool();
        }
        if (!artifactName(enabledName(filename), type) || (replace && !validHash(expected))) {
            reply({}, tr("Select one supported local content file."));
            return;
        }
        Directory folder;
        if (!openDestination(catalog, folder, false)) {
            reply({}, tr("The selected content folder is unavailable or unsafe."));
            return;
        }
        const auto current = fingerprint(folder.descriptor, filename);
        if (!current || (replace && current->sha512 != expected)) {
            reply({}, tr("The selected file is unreadable or has changed. Check its version again."));
            return;
        }
        const QPointer guardedContext(context);
        identifyVersion(current->sha512, context,
                        [catalog, identify, checkingUpdates, filename, sha512 = current->sha512, requestedProject = project.toString(),
                         requestedVersion = version.toString(), preview, confirmedPlan = confirmedPlan.toObject(), guardedContext,
                         reply = std::move(reply)](const ModPlatform::IndexedVersion& found, const QString& error) mutable {
                            if (!error.isEmpty()) {
                                reply({}, error);
                                return;
                            }
                            const auto projectId = found.addonId.toString();
                            if (!catalog.updateProject.isEmpty() && catalog.updateProject != projectId) {
                                reply({}, tr("The saved project metadata does not match this file. Check its update metadata."));
                                return;
                            }
                            if (checkingUpdates) {
                                if (guardedContext) {
                                    findResourceUpdate(catalog, filename, sha512, found, guardedContext.data(), std::move(reply));
                                }
                                return;
                            }
                            if (identify) {
                                reply(
                                    {
                                        { "filename", filename },
                                        { "sha512", sha512 },
                                        { "projectId", projectId },
                                        { "currentVersionId", found.fileId.toString() },
                                        { "currentVersion", found.version.left(128) },
                                        { "homepage", homepage(catalog.type, projectId) },
                                        { "dependencies", requiredDependencies(found) },
                                    },
                                    {});
                                return;
                            }
                            if (projectId != requestedProject || found.fileId.toString() == requestedVersion) {
                                reply({}, tr("The selected replacement must be a different version of the same Modrinth project."));
                                return;
                            }
                            if (guardedContext) {
                                fetchInstallPlan(catalog, projectId, requestedVersion, preview, confirmedPlan, guardedContext.data(),
                                                 std::move(reply), Source{ .filename = filename, .sha512 = sha512 });
                            }
                        });
        return;
    }

    if (selecting) {
        fetchInstallPlan(catalog, project.toString(), version.toString(), preview, confirmedPlan.toObject(), context, std::move(reply));
        return;
    }

    if (project.isUndefined()) {
        const auto offset = params.value("offset");
        const auto query = params.value("query");
        if ((!offset.isUndefined() && (offset.toInt(-1) < 0 || offset.toInt() > 1000)) ||
            (!query.isUndefined() && (!query.isString() || query.toString().toUtf8().size() > 256))) {
            reply({}, tr("Invalid Modrinth search query or page."));
            return;
        }
        const auto sorting = provider().getSortingMethods();
        const auto sortName = params.value("sort").toString("relevance");
        const auto sort = std::ranges::find(sorting, sortName, &ResourceAPI::SortingMethod::name);
        if (sort == sorting.end()) {
            reply({}, tr("Choose a supported Modrinth search sort."));
            return;
        }
        const int start = offset.toInt(0);
        const auto encoded = QString::fromUtf8(QUrl::toPercentEncoding(query.toString().trimmed()));
        const auto filters = params.value("filters").toObject();
        const auto gameVersion = filters.value("gameVersion").toString().trimmed();
        const auto loaderName = filters.value("loader").toString().trimmed().toLower();
        const auto category = filters.value("category").toString().trimmed().toLower();
        static const QRegularExpression s_categoryPattern(QStringLiteral("\\A[a-z0-9][a-z0-9_ -]{0,63}\\z"));
        auto chosenLoaders = catalog.loaders;
        if (!loaderName.isEmpty()) {
            const auto loader = ModLoaderType::fromString(loaderName);
            if (type != ModPlatform::ResourceType::Mod || loader == ModLoaderType::DataPack || !provider().supportsModLoader(loader)) {
                reply({}, tr("Choose a Modrinth loader for mod searches."));
                return;
            }
            chosenLoaders = { loader };
        }
        if ((!gameVersion.isEmpty() && !s_versionPattern.match(gameVersion).hasMatch()) ||
            (!category.isEmpty() && !s_categoryPattern.match(category).hasMatch())) {
            reply({}, tr("Enter a valid Minecraft version or Modrinth category."));
            return;
        }
        if (type == ModPlatform::ResourceType::TexturePack && !gameVersion.isEmpty() && Version(gameVersion) > Version("1.6")) {
            reply({}, tr("Use Resource Packs for this Minecraft version."));
            return;
        }
        const auto spec = provider().searchProjects({
            .type = providerType(type),
            .offset = start,
            .search = encoded,
            .sorting = *sort,
            .loaders = chosenLoaders,
            .versions = std::vector<Version>{ Version(gameVersion.isEmpty() ? catalog.gameVersion : gameVersion) },
            .categoryIds = category.isEmpty() ? QStringList{} : QStringList{ category },
        });
        publicModrinthRequest<QList<ModPlatform::IndexedPack>>(
            spec, context, [type, start, reply = std::move(reply)](const QList<ModPlatform::IndexedPack>& projects, const QString& error) {
                if (!error.isEmpty()) {
                    reply({}, error);
                    return;
                }
                QJsonArray matches;
                for (const auto& pack : projects) {
                    const auto id = pack.addonId.toString();
                    if (pack.resourceType != providerType(type) || !validId(id)) {
                        continue;
                    }
                    matches.append(QJsonObject{
                        { "id", id },
                        { "name", pack.name.left(128) },
                        { "description", pack.description.left(512) },
                        { "author", pack.authors.isEmpty() ? QString{} : pack.authors.first().name.left(128) },
                    });
                    if (matches.size() == ResourceAPI::SearchPageSize) {
                        break;
                    }
                }
                const int next = start + ResourceAPI::SearchPageSize;
                reply(
                    {
                        { "projects", matches },
                        {
                            "nextOffset",
                            projects.size() >= ResourceAPI::SearchPageSize && next <= 1000 ? QJsonValue(next)
                                                                                           : QJsonValue(QJsonValue::Null),
                        },
                    },
                    {});
            });
        return;
    }

    fetchVersions(catalog, project.toString(), context,
                  [catalog, reply = std::move(reply)](const ModPlatform::IndexedPack::Ptr& pack,
                                                      const QList<ModPlatform::IndexedVersion>& versions, const QString& error) {
                      if (!error.isEmpty()) {
                          reply({}, error);
                          return;
                      }
                      QJsonArray result;
                      for (const auto& item : versions) {
                          if (!InstanceDownloadPolicy::allowedRelease(catalog.releaseTypes, item)) {
                              continue;
                          }
                          const auto dependencies = requiredDependencies(item);
                          QJsonArray listed;
                          for (qsizetype i = 0; i < qMin<qsizetype>(dependencies.size(), 20); ++i) {
                              listed.append(dependencies.at(i));
                          }
                          const auto optional = catalog.type == ModPlatform::ResourceType::Mod
                                                    ? std::ranges::count(item.dependencies, ModPlatform::DependencyType::OPTIONAL,
                                                                         &ModPlatform::Dependency::type)
                                                    : 0;
                          result.append(QJsonObject{
                              { "id", item.fileId.toString() },
                              { "name", item.version.left(128) },
                              { "filename", item.fileName },
                              { "releaseType", item.versionType.toModrinth() },
                              { "requiredDependencies", dependencies.size() },
                              { "optionalDependencies", static_cast<qsizetype>(optional) },
                              { "dependencies", listed },
                          });
                          if (result.size() == g_maxVersions) {
                              break;
                          }
                      }
                      const auto webLink = [](const QString& raw) {
                          if (raw.size() > 8192) {
                              return QString{};
                          }
                          const QUrl url(raw, QUrl::StrictMode);
                          return url.isValid() && url.scheme() == "https" && !url.host().isEmpty() && !url.authority().contains('@')
                                     ? url.toString(QUrl::FullyEncoded)
                                     : QString{};
                      };
                      const auto& details = pack->extraData;
                      auto body = (details.body.isEmpty() ? pack->description : details.body).left(32768);
                      if (!body.isEmpty() && body.at(body.size() - 1).isHighSurrogate()) {
                          body.chop(1);
                      }
                      const QJsonObject projectData{
                          { "body", body },
                          { "archived", details.status == "archived" },
                          { "homepage", homepage(catalog.type, pack->addonId.toString()) },
                          { "issues", webLink(details.issuesUrl) },
                          { "source", webLink(details.sourceUrl) },
                          { "wiki", webLink(details.wikiUrl) },
                          { "discord", webLink(details.discordUrl) },
                      };
                      reply({ { "versions", result }, { "project", projectData } }, {});
                  });
}

}  // namespace Sheep

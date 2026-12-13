// SPDX-License-Identifier: GPL-3.0-only

#include "InstanceDownloads.h"

#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QJsonArray>
#include <QJsonDocument>
#include <QPointer>
#include <QRegularExpression>
#include <QTemporaryDir>
#include <QUuid>
#include <algorithm>
#include <cerrno>
#include <dirent.h>
#include <fcntl.h>
#include <memory>
#include <sys/stat.h>
#include <unistd.h>
#include <utility>

#include "Application.h"
#include "BuildConfig.h"
#include "InstanceDownloadPolicy.h"
#include "Json.h"
#include "minecraft/MinecraftInstance.h"
#include "minecraft/PackProfile.h"
#include "minecraft/mod/MetadataHandler.h"
#include "modplatform/modrinth/ModrinthAPI.h"
#include "net/ChecksumValidator.h"
#include "net/FileSink.h"

namespace Sheep {
namespace {

using Reply = std::function<void(QJsonObject, QString)>;
using ModPlatform::IndexedPack;
using ModPlatform::IndexedVersion;
using ModPlatform::ResourceType;
using InstanceDownloadPolicy::InstalledHashes;

constexpr qsizetype maxVersions = 80;
constexpr qsizetype maxArtifactBytes = 256 * 1024 * 1024;
constexpr qsizetype maxDependencyProjects = 32;
constexpr qsizetype maxDependencyEdges = 256;
constexpr int directoryFlags = O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC;

QString tr(const char* text)
{
    return QCoreApplication::translate("InstanceDownloads", text);
}

struct Catalog {
    ResourceType type = ResourceType::Unknown;
    QString gameVersion;
    QSet<ModLoaderType> loaders;
    QString instanceRoot;
    QString destination;
    std::vector<ModPlatform::IndexedVersionType> releaseTypes;
    bool automaticDependencies = false;
};

const ResourceAPI& provider()
{
    return ModrinthAPI::get();
}

bool validId(const QString& id)
{
    static const QRegularExpression pattern(QStringLiteral("\\A[A-Za-z0-9_-]{1,64}\\z"));
    return pattern.match(id).hasMatch();
}

ResourceType sectionType(const QString& section)
{
    if (section == "mods")
        return ResourceType::Mod;
    if (section == "resourcepacks")
        return ResourceType::ResourcePack;
    if (section == "shaderpacks")
        return ResourceType::ShaderPack;
    if (section == "datapacks")
        return ResourceType::DataPack;
    return ResourceType::Unknown;
}

QString destinationFor(MinecraftInstance* instance, ResourceType type)
{
    switch (type) {
        case ResourceType::Mod:
            return instance->modsRoot();
        case ResourceType::ResourcePack:
            return instance->resourcePacksDir();
        case ResourceType::ShaderPack:
            return instance->shaderPacksDir();
        case ResourceType::DataPack:
            return instance->settings()->get("GlobalDataPacksEnabled").toBool() ? instance->dataPacksDir() : QString{};
        default:
            return {};
    }
}

// Reuse Prism's URL construction and parsers without optional provider authorization headers.
template <typename T, typename Callback>
void publicRequest(Net::RPC::Spec<T> spec, QObject* context, Callback callback)
{
    spec.first.options = Net::Request::Option::NoOptions;
    auto request = Net::Request::makeCustomRequest(spec.first);
    auto sink = std::make_unique<Net::RPC::Sink<T>>(std::move(spec.second));
    auto* result = sink->result();
    request->setSink(std::move(sink));
    auto task = makeShared<NetJob>(tr("Modrinth catalog"), APPLICATION->network());
    task->setAskRetry(false);
    task->addNetAction(request);
    QObject::connect(task.get(), &Task::finished, context, [task, result, callback = std::move(callback)]() mutable {
        if (task->wasSuccessful()) {
            callback(std::move(*result), {});
        } else {
            const auto reason = task->failReason();
            callback(T{}, reason.isEmpty() ? tr("The Modrinth request did not complete.") : reason);
        }
    }, Qt::SingleShotConnection);
    task->start();
}

bool artifactUrl(const QUrl& url)
{
    return url.isValid() && url.scheme() == "https" && url.host() == BuildConfig.MODRINTH_DOWNLOAD_HOST &&
           url.userInfo().isEmpty() && (url.port() == -1 || url.port() == 443);
}

bool artifactName(const QString& name, ResourceType type)
{
    if (name.isEmpty() || name.startsWith(u'.') || name.toUtf8().size() > 255 || name.contains(u'/') || name.contains(u'\\') ||
        std::ranges::any_of(name, [](QChar c) { return c.category() == QChar::Other_Control; })) {
        return false;
    }
    const auto extension = QFileInfo(name).suffix().toLower();
    return extension == "zip" || (type == ResourceType::Mod && (extension == "jar" || extension == "litemod"));
}

std::optional<QCryptographicHash::Algorithm> artifactHash(const IndexedVersion& version)
{
    static const QRegularExpression hex(QStringLiteral("\\A[0-9a-fA-F]+\\z"));
    if (!hex.match(version.hash).hasMatch())
        return {};
    if (version.hashType == "sha512" && version.hash.size() == 128)
        return QCryptographicHash::Sha512;
    if (version.hashType == "sha1" && version.hash.size() == 40)
        return QCryptographicHash::Sha1;
    return {};
}

QJsonArray requiredDependencies(const IndexedVersion& version)
{
    QJsonArray required;
    for (const auto& dependency : version.dependencies) {
        if (dependency.type == ModPlatform::DependencyType::REQUIRED) {
            required.append(QJsonObject{{"projectId", dependency.addonId.toString().left(64)}, {"versionId", dependency.version.left(64)}});
        }
    }
    return required;
}

bool installableVersion(const IndexedVersion& version, const Catalog& catalog, const QString& projectId)
{
    return version.addonId.toString() == projectId && validId(version.fileId.toString()) &&
           version.mcVersion.contains(catalog.gameVersion) &&
           (catalog.type != ResourceType::Mod || version.loaders.intersects(catalog.loaders)) &&
           artifactUrl(QUrl(version.downloadUrl)) && artifactName(version.fileName, catalog.type) && artifactHash(version).has_value();
}

void fetchVersions(const Catalog& catalog, const QString& requestedProject, QObject* context,
                   std::function<void(QList<IndexedVersion>, QString)> reply)
{
    const QPointer guardedContext(context);
    publicRequest<IndexedPack>(provider().getProject(requestedProject), context, [catalog, reply = std::move(reply), guardedContext](IndexedPack project, QString error) mutable {
        if (!error.isEmpty()) {
            reply({}, error);
            return;
        }
        if (!guardedContext)
            return;
        const auto projectId = project.addonId.toString();
        if (project.resourceType != catalog.type || !validId(projectId)) {
            reply({}, tr("This Modrinth project does not match the instance content type."));
            return;
        }

        auto pack = std::make_shared<IndexedPack>(std::move(project));
        const auto url = provider().getVersionsURL({
            .pack = pack, .mcVersions = std::vector<Version>{Version(catalog.gameVersion)},
            .loaders = catalog.loaders, .resourceType = catalog.type,
        });
        if (!url) {
            reply({}, tr("Modrinth did not provide a version catalog."));
            return;
        }

        Net::RPC::Spec<QList<IndexedVersion>> spec{
            {.url = QUrl(*url)},
            [catalog, projectId](const QByteArray& bytes) -> Result<QList<IndexedVersion>> {
                const auto doc = QJsonDocument::fromJson(bytes);
                if (!doc.isArray())
                    return std::unexpected(tr("Modrinth returned an invalid version catalog."));
                QList<IndexedVersion> versions;
                for (const auto& entry : doc.array()) {
                    auto object = entry.toObject();
                    auto version = provider().loadIndexedPackVersion(object, catalog.type);
                    if (version && installableVersion(*version, catalog, projectId))
                        versions.append(std::move(*version));
                }
                std::ranges::sort(versions, [](const IndexedVersion& a, const IndexedVersion& b) {
                    return a.date == b.date ? a.fileId.toString() < b.fileId.toString() : a.date > b.date;
                });
                return versions;
            },
        };
        publicRequest<QList<IndexedVersion>>(std::move(spec), guardedContext.data(), std::move(reply));
    });
}

struct Directory {
    int descriptor = -1;
    ~Directory()
    {
        if (descriptor != -1)
            ::close(descriptor);
    }
};

QStringList destinationParts(const Catalog& catalog)
{
    if (catalog.instanceRoot.isEmpty() || catalog.destination.isEmpty())
        return {};
    const auto relative = QDir(catalog.instanceRoot).relativeFilePath(QDir::cleanPath(catalog.destination));
    const auto parts = relative.split('/', Qt::SkipEmptyParts);
    if (QDir::isAbsolutePath(relative) || parts.contains(".") || parts.contains(".."))
        return {};
    return parts;
}

bool openDestination(const Catalog& catalog, Directory& directory, bool create = true)
{
    const auto parts = destinationParts(catalog);
    if (parts.isEmpty())
        return false;
    directory.descriptor = ::open(QFile::encodeName(catalog.instanceRoot).constData(), directoryFlags);
    for (const auto& part : parts) {
        if (directory.descriptor == -1)
            return false;
        const auto name = QFile::encodeName(part);
        int next = ::openat(directory.descriptor, name.constData(), directoryFlags);
        if (next == -1 && errno == ENOENT && create) {
            if (::mkdirat(directory.descriptor, name.constData(), 0700) == 0 || errno == EEXIST)
                next = ::openat(directory.descriptor, name.constData(), directoryFlags);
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
    static const QRegularExpression pattern(QStringLiteral("\\A[0-9a-f]{128}\\z"));
    return pattern.match(hash).hasMatch();
}

struct Fingerprint {
    QString sha512;
    QString sha1;
    struct stat info {};
};

std::optional<Fingerprint> fingerprint(int directory, const QString& filename, bool includeSha1 = false)
{
    const auto name = QFile::encodeName(filename);
    const int fd = ::openat(directory, name.constData(), O_RDONLY | O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC);
    if (fd == -1)
        return {};
    QFile file;
    if (!file.open(fd, QIODevice::ReadOnly, QFileDevice::AutoCloseHandle)) {
        ::close(fd);
        return {};
    }

    Fingerprint result;
    if (::fstat(fd, &result.info) != 0 || !S_ISREG(result.info.st_mode) || (!includeSha1 && result.info.st_nlink != 1) ||
        result.info.st_size <= 0 || result.info.st_size > maxArtifactBytes) {
        return {};
    }
    QCryptographicHash hash(QCryptographicHash::Sha512);
    QCryptographicHash sha1(QCryptographicHash::Sha1);
    for (off_t remaining = result.info.st_size; remaining > 0;) {
        const auto chunk = file.read(qMin<off_t>(remaining, 256 * 1024));
        if (chunk.isEmpty())
            return {};
        hash.addData(chunk);
        if (includeSha1)
            sha1.addData(chunk);
        remaining -= chunk.size();
    }
    struct stat after {};
    if (::fstat(fd, &after) != 0 || after.st_size != result.info.st_size || after.st_mtime != result.info.st_mtime ||
        after.st_ctime != result.info.st_ctime) {
        return {};
    }
    result.sha512 = QString::fromLatin1(hash.result().toHex());
    if (includeSha1)
        result.sha1 = QString::fromLatin1(sha1.result().toHex());
    return result;
}

void identifyVersion(const QString& sha512, QObject* context, std::function<void(IndexedVersion, QString)> reply)
{
    // Only a content hash is sent. The local file and filename remain on disk.
    Net::RPC::Spec<IndexedVersion> spec{
        {.url = QUrl(BuildConfig.MODRINTH_PROD_URL + "/version_file/" + sha512 + "?algorithm=sha512")},
        [](const QByteArray& bytes) -> Result<IndexedVersion> {
            const auto doc = QJsonDocument::fromJson(bytes);
            if (!doc.isObject())
                return std::unexpected(tr("Modrinth returned an invalid identification response."));
            auto object = doc.object();
            auto version = provider().loadIndexedPackVersion(object, ResourceType::Mod);
            if (!version || !validId(version->addonId.toString()) || !validId(version->fileId.toString()))
                return std::unexpected(tr("Modrinth did not identify this file."));
            return version;
        },
    };
    publicRequest<IndexedVersion>(std::move(spec), context, std::move(reply));
}

struct InstallPlan {
    QList<IndexedVersion> dependencies;
    QJsonArray manualDependencies;
    qsizetype manualCount = 0;

    QJsonObject toJson() const
    {
        QJsonArray files;
        for (const auto& item : dependencies) {
            files.append(QJsonObject{{"projectId", item.addonId.toString()}, {"versionId", item.fileId.toString()},
                                     {"name", item.version.left(128)}, {"filename", item.fileName}, {"hash", item.hash},
                                     {"hashType", item.hashType}});
        }
        return {{"dependencies", files}, {"manualDependencies", manualDependencies}, {"manualCount", manualCount}};
    }
};

Result<InstalledHashes> installedHashes(const Catalog& catalog)
{
    Directory folder;
    if (!openDestination(catalog, folder, false)) {
        if (QFileInfo::exists(catalog.destination) || QFileInfo(catalog.destination).isSymLink())
            return std::unexpected(tr("The mods folder could not be checked safely."));
        return InstalledHashes{};
    }
    const int scan = ::dup(folder.descriptor);
    if (scan == -1)
        return std::unexpected(tr("The mods folder could not be read."));
    std::unique_ptr<DIR, decltype(&::closedir)> entries(::fdopendir(scan), ::closedir);
    if (!entries) {
        ::close(scan);
        return std::unexpected(tr("The mods folder could not be read."));
    }
    InstalledHashes hashes;
    constexpr off_t maxScanBytes = 1024 * 1024 * 1024;
    off_t bytes = 0;
    int count = 0;
    for (;;) {
        errno = 0;
        const auto* entry = ::readdir(entries.get());
        if (!entry) {
            if (errno != 0)
                return std::unexpected(tr("The mods folder could not be read."));
            break;
        }
        const auto filename = QFile::decodeName(entry->d_name);
        if (!artifactName(enabledName(filename), ResourceType::Mod))
            continue;
        struct stat info {};
        if (::fstatat(folder.descriptor, entry->d_name, &info, AT_SYMLINK_NOFOLLOW) != 0 || !S_ISREG(info.st_mode))
            continue;
        if (++count > 1024 || info.st_size > maxScanBytes - bytes)
            return std::unexpected(tr("The mods folder is too large to check for installed dependencies."));
        bytes += info.st_size;
        const auto file = fingerprint(folder.descriptor, filename, true);
        if (!file)
            continue;
        if (filename == enabledName(filename)) {
            ++hashes.enabled[file->sha512];
            ++hashes.enabled[file->sha1];
        } else {
            hashes.disabled.insert(file->sha512);
            hashes.disabled.insert(file->sha1);
        }
    }
    return hashes;
}

class DependencyResolver final : public std::enable_shared_from_this<DependencyResolver> {
   public:
    using Completion = std::function<void(InstallPlan, QString)>;

    DependencyResolver(Catalog catalog, QObject* context, InstalledHashes hashes, Completion completion)
        : m_catalog(std::move(catalog)), m_context(context), m_hashes(std::move(hashes)), m_completion(std::move(completion))
    {}

    void start(const IndexedVersion& selected)
    {
        m_selected.insert(selected.addonId.toString(), selected.fileId.toString());
        m_projectsByVersion.insert(selected.fileId.toString(), selected.addonId.toString());
        appendRequirements(selected);
        advance();
    }

   private:
    void appendRequirements(const IndexedVersion& version)
    {
        for (const auto& dependency : version.dependencies) {
            if (dependency.type != ModPlatform::DependencyType::REQUIRED)
                continue;
            if (++m_edges > maxDependencyEdges)
                break;
            m_pending.append(dependency);
        }
    }

    void advance()
    {
        while (!m_pending.isEmpty() && m_context) {
            if (m_edges > maxDependencyEdges || m_selected.size() > maxDependencyProjects) {
                m_completion({}, tr("This version has too many required dependencies to install together."));
                return;
            }
            // Process known exact requirements before choosing among project-only requirements.
            const auto exact = std::ranges::find_if(m_pending, [](const auto& edge) { return !edge.version.isEmpty(); });
            auto dependency = m_pending.takeAt(exact == m_pending.end() ? 0 : std::distance(m_pending.begin(), exact));
            auto project = dependency.addonId.toString();
            const auto requiredVersion = dependency.version;
            if ((!project.isEmpty() && !validId(project)) || (!requiredVersion.isEmpty() && !validId(requiredVersion)) ||
                (project.isEmpty() && requiredVersion.isEmpty())) {
                m_completion({}, tr("A required Modrinth dependency has no valid project or version reference."));
                return;
            }
            if (project.isEmpty()) {
                if (const auto known = m_projectsByVersion.constFind(requiredVersion); known != m_projectsByVersion.cend()) {
                    project = *known;
                } else {
                    fetchProjectForVersion(dependency);
                    return;
                }
            }
            if (const auto chosen = m_selected.constFind(project); chosen != m_selected.cend()) {
                if (!requiredVersion.isEmpty() && *chosen != requiredVersion) {
                    m_completion({}, tr("Required dependencies specify conflicting versions of Modrinth project %1.").arg(project));
                    return;
                }
                continue;
            }
            fetchVersions(m_catalog, project, m_context.data(),
                          [self = shared_from_this(), project, requiredVersion](QList<IndexedVersion> versions, QString error) {
                              self->selectVersion(project, requiredVersion, versions, error);
                          });
            return;
        }
        if (m_context)
            m_completion(std::move(m_plan), {});
    }

    void fetchProjectForVersion(const ModPlatform::Dependency& dependency)
    {
        const auto versionId = dependency.version;
        const auto url = provider().getDependencyURL({.dependency = dependency, .mcVersion = Version(m_catalog.gameVersion),
                                                      .loader = m_catalog.loaders});
        if (!url) {
            m_completion({}, tr("Modrinth did not provide required version %1.").arg(versionId));
            return;
        }
        Net::RPC::Spec<QString> spec{
            {.url = QUrl(*url)},
            [versionId](const QByteArray& bytes) -> Result<QString> {
                const auto object = QJsonDocument::fromJson(bytes).object();
                const auto project = object.value("project_id").toString();
                if (!validId(project) || object.value("id").toString() != versionId)
                    return std::unexpected(tr("Modrinth returned an invalid dependency version."));
                return project;
            },
        };
        publicRequest<QString>(std::move(spec), m_context.data(), [self = shared_from_this(), dependency](QString project, QString error) {
            if (!error.isEmpty()) {
                self->m_completion({}, tr("Could not resolve required version %1. %2").arg(dependency.version, error));
                return;
            }
            self->m_projectsByVersion.insert(dependency.version, project);
            self->m_pending.prepend(dependency);
            self->advance();
        });
    }

    void selectVersion(const QString& project, const QString& versionId, const QList<IndexedVersion>& versions, const QString& error)
    {
        if (!error.isEmpty()) {
            m_completion({}, tr("Could not resolve required Modrinth project %1. %2").arg(project, error));
            return;
        }
        const auto selection = InstanceDownloadPolicy::selectDependency(versions, versionId, m_catalog.releaseTypes, m_hashes);
        if (!selection) {
            const auto message = selection.error() == InstanceDownloadPolicy::DependencyError::InstalledConflict
                ? tr("An installed file for required Modrinth project %1 is disabled or conflicts with the required version.")
                : tr("No compatible version of required Modrinth project %1 is available for this instance and its update channels.");
            m_completion({}, message.arg(project));
            return;
        }
        const auto& selected = *selection->version;
        m_selected.insert(project, selected.fileId.toString());
        m_projectsByVersion.insert(selected.fileId.toString(), project);
        if (!selection->installed)
            m_plan.dependencies.append(selected);
        appendRequirements(selected);
        if (m_selected.size() > maxDependencyProjects || m_edges > maxDependencyEdges) {
            m_completion({}, tr("This version has too many required dependencies to install together."));
            return;
        }
        advance();
    }

    Catalog m_catalog;
    QPointer<QObject> m_context;
    InstalledHashes m_hashes;
    Completion m_completion;
    QHash<QString, QString> m_selected;
    QHash<QString, QString> m_projectsByVersion;
    QList<ModPlatform::Dependency> m_pending;
    qsizetype m_edges = 0;
    InstallPlan m_plan;
};

QString homepage(ResourceType type, const QString& project)
{
    return QString("https://modrinth.com/%1/%2").arg(Modrinth::Parse::resourceTypeParameter(type), project);
}

bool sameFileAt(int directory, const QByteArray& name, const struct stat& expected)
{
    struct stat actual {};
    return ::fstatat(directory, name.constData(), &actual, AT_SYMLINK_NOFOLLOW) == 0 && S_ISREG(actual.st_mode) &&
           actual.st_dev == expected.st_dev && actual.st_ino == expected.st_ino && actual.st_size == expected.st_size &&
           actual.st_mtime == expected.st_mtime;
}

QString replaceArtifact(const Catalog& catalog, int destination, const QByteArray& stage, const Source& source, QString& backupPath)
{
    const auto current = fingerprint(destination, source.filename);
    if (!current || current->sha512 != source.sha512)
        return tr("The selected file changed during the download. Check its version again.");

    Directory root;
    root.descriptor = ::open(QFile::encodeName(catalog.instanceRoot).constData(), directoryFlags);
    if (root.descriptor == -1)
        return tr("Could not open the instance backup location.");
    constexpr auto backupFolder = ".sheep-resource-backups";
    if (::mkdirat(root.descriptor, backupFolder, 0700) == -1 && errno != EEXIST)
        return tr("Could not create an instance-local backup folder.");
    Directory backup;
    backup.descriptor = ::openat(root.descriptor, backupFolder, directoryFlags);
    if (backup.descriptor == -1)
        return tr("The instance backup location is not a regular folder.");

    const auto name = QFile::encodeName(source.filename);
    const auto backupName = QFile::encodeName(QUuid::createUuid().toString(QUuid::Id128) + "-" + source.filename.left(64));
    if (::linkat(destination, name.constData(), backup.descriptor, backupName.constData(), 0) == -1)
        return tr("Could not preserve the previous file. The replacement was canceled.");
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

QString publishArtifact(const Catalog& catalog, const QString& temporary, const QString& filename,
                        const std::optional<Source>& replacement, QString& backupPath, struct stat* published = nullptr)
{
    Directory destination;
    if (!openDestination(catalog, destination, !replacement.has_value()))
        return tr("The content folder must be a regular directory inside the instance.");

    const auto encodedName = QFile::encodeName(filename);
    const auto disabledName = encodedName + ".disabled";
    struct stat info {};
    if (!replacement && (::fstatat(destination.descriptor, encodedName.constData(), &info, AT_SYMLINK_NOFOLLOW) == 0 ||
                         ::fstatat(destination.descriptor, disabledName.constData(), &info, AT_SYMLINK_NOFOLLOW) == 0)) {
        return tr("A file with this name is already present in the instance.");
    }

    QFile source(temporary);
    if (!source.open(QIODevice::ReadOnly))
        return tr("The verified download could not be opened.");
    const auto stage = QFile::encodeName(QString(".sheep-download-%1.part").arg(QUuid::createUuid().toString(QUuid::Id128)));
    const int fd = ::openat(destination.descriptor, stage.constData(), O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC, 0600);
    if (fd == -1)
        return tr("Could not stage the downloaded file in the instance.");

    QFile output;
    if (!output.open(fd, QIODevice::WriteOnly, QFileDevice::AutoCloseHandle)) {
        ::close(fd);
        ::unlinkat(destination.descriptor, stage.constData(), 0);
        return tr("Could not open the staged file.");
    }

    bool copied = true;
    while (!source.atEnd()) {
        const auto chunk = source.read(256 * 1024);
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
    if (copied && published)
        copied = ::fstatat(destination.descriptor, stage.constData(), published, AT_SYMLINK_NOFOLLOW) == 0;
    const int installed = copied ? ::linkat(destination.descriptor, stage.constData(), destination.descriptor, encodedName.constData(), 0) : -1;
    const int installError = errno;
    ::unlinkat(destination.descriptor, stage.constData(), 0);
    if (installed == 0)
        return {};
    return copied && installError == EEXIST ? tr("A file with this name is already present in the instance.")
                                            : tr("Could not add the verified file to the instance.");
}

class ArtifactSink final : public Net::FileSink {
   public:
    using FileSink::FileSink;

    InitResult init(QNetworkRequest& request) override
    {
        if (!artifactUrl(request.url()))
            return std::unexpected(tr("The download redirected away from the Modrinth CDN."));
        m_bytes = 0;
        return FileSink::init(request);
    }

    Result<> write(const QByteArray& data) override
    {
        if (data.size() > maxArtifactBytes - m_bytes)
            return std::unexpected(tr("The download is larger than 256 MiB."));
        m_bytes += data.size();
        return FileSink::write(data);
    }

   private:
    qsizetype m_bytes = 0;
};

// Write Prism's Packwiz metadata only after the complete install succeeds.
// Format it in our private staging directory, then publish through the same
// no-follow directory handles used for the verified downloads.
bool saveModIndex(const Catalog& catalog, const QDir& staging, IndexedVersion version, const QString& filename)
{
    Directory folder;
    if (!openDestination(catalog, folder, false) ||
        (::mkdirat(folder.descriptor, ".index", 0700) != 0 && errno != EEXIST))
        return false;
    Directory index;
    index.descriptor = ::openat(folder.descriptor, ".index", directoryFlags);
    if (index.descriptor < 0)
        return false;
    version.fileName = enabledName(filename);
    IndexedPack pack{};
    pack.addonId = version.addonId;
    pack.provider = ModPlatform::ResourceProvider::MODRINTH;
    pack.name = version.version;
    // Updates can preserve a local filename, including the .disabled suffix.
    pack.slug = "sheep-" + QString::fromLatin1(QCryptographicHash::hash(version.fileName.toUtf8(), QCryptographicHash::Sha256).toHex());
    auto record = Metadata::create(staging, pack, version);
    record.lockUpdate = false;
    Metadata::update(staging, record);
    const auto name = pack.slug + ".pw.toml";
    QFile source(staging.filePath(name));
    if (!source.open(QIODevice::ReadOnly))
        return false;
    const auto bytes = source.readAll();
    if (bytes.isEmpty() || bytes.size() != source.size())
        return false;
    const auto temporary = QUuid::createUuid().toByteArray(QUuid::Id128);
    const auto fd = ::openat(index.descriptor, temporary.constData(), O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC | O_WRONLY, 0600);
    if (fd < 0)
        return false;
    const bool written = ::write(fd, bytes.constData(), bytes.size()) == bytes.size();
    if (::close(fd) == 0 && written &&
        ::renameat(index.descriptor, temporary.constData(), index.descriptor, QFile::encodeName(name).constData()) == 0)
        return true;
    ::unlinkat(index.descriptor, temporary.constData(), 0);
    return false;
}

void downloadInstallPlan(const Catalog& catalog, const IndexedVersion& selected, InstallPlan plan, QObject* context, Reply reply,
                         std::optional<Source> replacement)
{
    auto temporary = std::make_shared<QTemporaryDir>();
    if (!temporary->isValid()) {
        reply({}, tr("Could not create temporary storage for the download."));
        return;
    }

    const auto filename = replacement ? replacement->filename : selected.fileName;
    if (replacement && QFileInfo(enabledName(filename)).suffix().compare(QFileInfo(selected.fileName).suffix(), Qt::CaseInsensitive) != 0) {
        reply({}, tr("The chosen file has a different extension and cannot replace this file safely."));
        return;
    }

    struct Artifact {
        QString filename;
        QString temporaryPath;
        IndexedVersion version;
        struct stat published {};
    };
    QList<Artifact> artifacts;
    auto task = makeShared<NetJob>(tr("Downloading from Modrinth"), APPLICATION->network());
    task->setAskRetry(false);
    const auto add = [&](const IndexedVersion& version, const QString& name) {
        const auto path = temporary->filePath(QString::number(artifacts.size()));
        auto request = Net::Request::makeFile(QUrl(version.downloadUrl), path);
        request->setSink(std::make_unique<ArtifactSink>(path));
        request->addValidator(new Net::ChecksumValidator(*artifactHash(version), version.hash));
        task->addNetAction(request);
        artifacts.append(Artifact{name, path, version});
    };
    for (const auto& dependency : plan.dependencies)
        add(dependency, dependency.fileName);
    add(selected, filename);

    QObject::connect(task.get(), &Task::finished, context, [task, temporary, artifacts = std::move(artifacts), catalog, filename,
                                                           replacement = std::move(replacement), reply = std::move(reply)]() mutable {
        if (!task->wasSuccessful()) {
            const auto reason = task->failReason();
            reply({}, reason.isEmpty() ? tr("The Modrinth download did not complete.") : reason);
            return;
        }
        QString backup;
        qsizetype installed = 0;
        for (; installed < artifacts.size(); ++installed) {
            auto& item = artifacts[installed];
            const bool selectedFile = installed == artifacts.size() - 1;
            const auto error = publishArtifact(catalog, item.temporaryPath, item.filename,
                                               selectedFile ? replacement : std::nullopt, backup, &item.published);
            if (error.isEmpty())
                continue;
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
            if (!remaining.isEmpty())
                message += tr(" Check these dependency files in the instance: %1").arg(remaining.join(", "));
            reply({}, message);
            return;
        }
        QJsonObject result{{"filename", filename}, {"installedDependencies", artifacts.size() - 1}};
        if (catalog.type == ResourceType::Mod && !APPLICATION->settings()->get("ModMetadataDisabled").toBool()) {
            for (const auto& artifact : std::as_const(artifacts)) {
                if (!saveModIndex(catalog, QDir(temporary->path()), artifact.version, artifact.filename))
                    result.insert("metadataWarning", true);
            }
        }
        if (!backup.isEmpty())
            result.insert("backupPath", backup);
        reply(result, {});
    }, Qt::SingleShotConnection);
    task->start();
}

void fetchInstallPlan(const Catalog& catalog, const QString& project, const QString& selected, bool preview,
                      const QJsonObject& confirmedPlan, QObject* context, Reply reply, std::optional<Source> replacement = {})
{
    const QPointer guardedContext(context);
    fetchVersions(catalog, project, context,
        [catalog, selected, preview, confirmedPlan, guardedContext, replacement = std::move(replacement), reply = std::move(reply)]
        (QList<IndexedVersion> versions, QString error) mutable {
            if (!error.isEmpty()) {
                reply({}, error);
                return;
            }
            const auto match = std::ranges::find_if(versions, [&](const IndexedVersion& item) {
                return item.fileId.toString() == selected && InstanceDownloadPolicy::allowedRelease(catalog.releaseTypes, item);
            });
            if (match == versions.cend()) {
                reply({}, tr("That file version is unavailable for this instance and its update channels."));
                return;
            }
            const auto required = requiredDependencies(*match);
            auto complete = [catalog, version = *match, preview, confirmedPlan, guardedContext,
                                   replacement = std::move(replacement), reply = std::move(reply)](InstallPlan plan, QString failure) mutable {
                if (!failure.isEmpty()) {
                    reply({}, failure);
                    return;
                }
                const auto fileKey = [](const QString& filename) {
                    return enabledName(filename).toCaseFolded().normalized(QString::NormalizationForm_C);
                };
                QSet<QString> names{fileKey(replacement ? replacement->filename : version.fileName)};
                for (const auto& item : plan.dependencies) {
                    const auto key = fileKey(item.fileName);
                    if (names.contains(key)) {
                        reply({}, tr("The selected version and its dependencies contain conflicting filenames."));
                        return;
                    }
                    names.insert(key);
                }
                auto currentPlan = plan.toJson();
                currentPlan.insert("selectedHash", version.hash);
                currentPlan.insert("selectedFilename", replacement ? replacement->filename : version.fileName);
                currentPlan.insert("selectedVersionId", version.fileId.toString());
                if (preview) {
                    reply(currentPlan, {});
                } else if ((replacement || !plan.dependencies.isEmpty() || !plan.manualDependencies.isEmpty() || !confirmedPlan.isEmpty()) &&
                           confirmedPlan != currentPlan) {
                    reply({}, tr("Review the installation plan again. The files or dependency settings have changed."));
                } else if (guardedContext) {
                    downloadInstallPlan(catalog, version, std::move(plan), guardedContext.data(), std::move(reply), std::move(replacement));
                }
            };
            if (required.isEmpty() || !catalog.automaticDependencies) {
                auto manual = required;
                while (manual.size() > 20)
                    manual.removeLast();
                complete(InstallPlan{.manualDependencies = std::move(manual), .manualCount = required.size()}, {});
                return;
            }
            if (!guardedContext)
                return;
            auto hashes = installedHashes(catalog);
            if (!hashes) {
                complete({}, hashes.error());
                return;
            }
            auto resolver = std::make_shared<DependencyResolver>(catalog, guardedContext.data(), std::move(*hashes), std::move(complete));
            resolver->start(*match);
        });
}

}

void instanceDownloads(MinecraftInstance* instance, const QJsonObject& params, QObject* context, Reply reply)
{
    const auto type = sectionType(params.value("section").toString());
    if (!instance || type == ResourceType::Unknown) {
        reply({}, tr("Choose a supported instance content type."));
        return;
    }
    const auto action = params.value("action");
    const bool install = action == "install" || action == "replace";
    const auto fileId = params.value("fileId");
    const auto source = params.value("source");
    const bool identify = !fileId.isUndefined();
    const auto project = params.value("projectId");
    const auto version = params.value("versionId");
    const bool preview = action.isUndefined() && !version.isUndefined();
    const bool replace = action == "replace" || (preview && source.isObject());
    const auto confirmedPlan = params.value("confirmedPlan");
    const bool selecting = install || preview;
    if ((!action.isUndefined() && !install) || (!project.isUndefined() && !validId(project.toString())) ||
        (!confirmedPlan.isUndefined() && (!install || !confirmedPlan.isObject())) ||
        (selecting && (!validId(project.toString()) || !validId(version.toString()))) ||
        (replace ? !source.isObject() : !source.isUndefined()) ||
        (identify && (selecting || !project.isUndefined() || !artifactName(enabledName(fileId.toString()), type)))) {
        reply({}, tr("Invalid Modrinth project or version request."));
        return;
    }

    Catalog catalog;
    catalog.type = type;
    auto* settings = APPLICATION->settings();
    catalog.releaseTypes = ModPlatform::IndexedVersionType::fromStringList(Json::toStringList(settings->get("ModUpdateReleaseTypes").toString()));
    catalog.automaticDependencies = type == ResourceType::Mod && !settings->get("ModDependenciesDisabled").toBool();
    auto* profile = instance->getPackProfile();
    catalog.gameVersion = profile->storedComponentVersion("net.minecraft");
    static const QRegularExpression versionPattern(QStringLiteral("\\A[A-Za-z0-9][A-Za-z0-9_. -]{0,63}\\z"));
    if (!versionPattern.match(catalog.gameVersion).hasMatch()) {
        reply({}, tr("The instance does not have a supported Minecraft version."));
        return;
    }
    if (type == ResourceType::Mod) {
        for (const auto loader : profile->getSupportedModLoadersOrOverride()) {
            if (provider().supportsModLoader(loader) && loader != ModLoaderType::DataPack)
                catalog.loaders.insert(loader);
        }
        if (catalog.loaders.isEmpty() && !identify) {
            reply({}, tr("Select a supported mod loader before browsing Modrinth mods."));
            return;
        }
    }
    catalog.instanceRoot = QFileInfo(instance->instanceRoot()).canonicalFilePath();
    catalog.destination = destinationFor(instance, type);
    if (type == ResourceType::DataPack && catalog.destination.isEmpty()) {
        reply({}, tr("Enable the instance-wide data pack folder before browsing Modrinth data packs."));
        return;
    }
    if (selecting && destinationParts(catalog).isEmpty()) {
        reply({}, tr("Select an instance-owned content folder before installing."));
        return;
    }

    if (identify || replace) {
        const auto sourceObject = source.toObject();
        const auto filename = identify ? fileId.toString() : sourceObject.value("filename").toString();
        const auto expected = sourceObject.value("sha512").toString();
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
        identifyVersion(current->sha512, context, [catalog, identify, filename, sha512 = current->sha512, requestedProject = project.toString(),
                                                  requestedVersion = version.toString(), preview, confirmedPlan = confirmedPlan.toObject(), guardedContext,
                                                  reply = std::move(reply)](IndexedVersion found, QString error) mutable {
            if (!error.isEmpty()) {
                reply({}, error);
                return;
            }
            const auto projectId = found.addonId.toString();
            if (identify) {
                reply({{"filename", filename}, {"sha512", sha512}, {"projectId", projectId},
                       {"currentVersionId", found.fileId.toString()}, {"currentVersion", found.version.left(128)},
                       {"homepage", homepage(catalog.type, projectId)}, {"dependencies", requiredDependencies(found)}}, {});
                return;
            }
            if (projectId != requestedProject || found.fileId.toString() == requestedVersion) {
                reply({}, tr("The selected replacement must be a different version of the same Modrinth project."));
                return;
            }
            if (guardedContext)
                fetchInstallPlan(catalog, projectId, requestedVersion, preview, confirmedPlan, guardedContext.data(), std::move(reply),
                                 Source{filename, sha512});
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
        const int start = offset.toInt(0);
        const auto encoded = QString::fromUtf8(QUrl::toPercentEncoding(query.toString().trimmed()));
        const auto spec = provider().searchProjects({
            .type = type, .offset = start, .search = encoded,
            .loaders = catalog.loaders, .versions = std::vector<Version>{Version(catalog.gameVersion)},
        });
        publicRequest<QList<IndexedPack>>(spec, context, [type, start, reply = std::move(reply)](QList<IndexedPack> projects, QString error) {
            if (!error.isEmpty()) {
                reply({}, error);
                return;
            }
            QJsonArray matches;
            for (const auto& pack : projects) {
                const auto id = pack.addonId.toString();
                if (pack.resourceType != type || !validId(id))
                    continue;
                matches.append(QJsonObject{{"id", id}, {"name", pack.name.left(128)}, {"description", pack.description.left(512)},
                                           {"author", pack.authors.isEmpty() ? QString{} : pack.authors.first().name.left(128)}});
                if (matches.size() == ResourceAPI::SearchPageSize)
                    break;
            }
            const int next = start + ResourceAPI::SearchPageSize;
            reply({{"projects", matches}, {"nextOffset", projects.size() >= ResourceAPI::SearchPageSize && next <= 1000
                                                             ? QJsonValue(next) : QJsonValue(QJsonValue::Null)}}, {});
        });
        return;
    }

    fetchVersions(catalog, project.toString(), context, [catalog, reply = std::move(reply)](QList<IndexedVersion> versions, QString error) {
        if (!error.isEmpty()) {
            reply({}, error);
            return;
        }
        QJsonArray result;
        for (const auto& item : versions) {
            if (!InstanceDownloadPolicy::allowedRelease(catalog.releaseTypes, item))
                continue;
            auto dependencies = requiredDependencies(item);
            QJsonArray listed;
            for (qsizetype i = 0; i < qMin<qsizetype>(dependencies.size(), 20); ++i)
                listed.append(dependencies.at(i));
            result.append(QJsonObject{{"id", item.fileId.toString()}, {"name", item.version.left(128)}, {"filename", item.fileName},
                                      {"releaseType", item.versionType.toModrinth()}, {"requiredDependencies", dependencies.size()},
                                      {"dependencies", listed}});
            if (result.size() == maxVersions)
                break;
        }
        reply({{"versions", result}}, {});
    });
}

}

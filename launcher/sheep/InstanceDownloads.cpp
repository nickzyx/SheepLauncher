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
#include <fcntl.h>
#include <memory>
#include <sys/stat.h>
#include <unistd.h>
#include <utility>

#include "Application.h"
#include "BuildConfig.h"
#include "minecraft/MinecraftInstance.h"
#include "minecraft/PackProfile.h"
#include "modplatform/modrinth/ModrinthAPI.h"
#include "net/ChecksumValidator.h"
#include "net/FileSink.h"

namespace Sheep {
namespace {

using Reply = std::function<void(QJsonObject, QString)>;
using ModPlatform::IndexedPack;
using ModPlatform::IndexedVersion;
using ModPlatform::ResourceType;

constexpr qsizetype maxVersions = 80;
constexpr qsizetype maxArtifactBytes = 256 * 1024 * 1024;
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
                std::ranges::sort(versions, [](const IndexedVersion& a, const IndexedVersion& b) { return a.date > b.date; });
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
    struct stat info {};
};

std::optional<Fingerprint> fingerprint(int directory, const QString& filename)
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
    if (::fstat(fd, &result.info) != 0 || !S_ISREG(result.info.st_mode) || result.info.st_nlink != 1 ||
        result.info.st_size <= 0 || result.info.st_size > maxArtifactBytes) {
        return {};
    }
    QCryptographicHash hash(QCryptographicHash::Sha512);
    for (off_t remaining = result.info.st_size; remaining > 0;) {
        const auto chunk = file.read(qMin<off_t>(remaining, 256 * 1024));
        if (chunk.isEmpty())
            return {};
        hash.addData(chunk);
        remaining -= chunk.size();
    }
    struct stat after {};
    if (::fstat(fd, &after) != 0 || after.st_size != result.info.st_size || after.st_mtime != result.info.st_mtime ||
        after.st_ctime != result.info.st_ctime) {
        return {};
    }
    result.sha512 = QString::fromLatin1(hash.result().toHex());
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
                        const std::optional<Source>& replacement, QString& backupPath)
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

void downloadArtifact(const Catalog& catalog, const IndexedVersion& version, QObject* context, Reply reply,
                      std::optional<Source> replacement)
{
    auto temporary = std::make_shared<QTemporaryDir>();
    if (!temporary->isValid()) {
        reply({}, tr("Could not create temporary storage for the download."));
        return;
    }

    const auto filename = replacement ? replacement->filename : version.fileName;
    if (replacement && QFileInfo(enabledName(filename)).suffix().compare(QFileInfo(version.fileName).suffix(), Qt::CaseInsensitive) != 0) {
        reply({}, tr("The chosen file has a different extension and cannot replace this file safely."));
        return;
    }
    const auto packagePath = temporary->filePath("modrinth-file");
    auto request = Net::Request::makeFile(QUrl(version.downloadUrl), packagePath);
    request->setSink(std::make_unique<ArtifactSink>(packagePath));
    request->addValidator(new Net::ChecksumValidator(*artifactHash(version), version.hash));
    auto task = makeShared<NetJob>(tr("Downloading from Modrinth"), APPLICATION->network());
    task->setAskRetry(false);
    task->addNetAction(request);
    QObject::connect(task.get(), &Task::finished, context, [task, temporary, packagePath, catalog, filename, replacement = std::move(replacement), reply = std::move(reply)] {
        if (!task->wasSuccessful()) {
            const auto reason = task->failReason();
            reply({}, reason.isEmpty() ? tr("The Modrinth download did not complete.") : reason);
            return;
        }
        QString backup;
        const auto error = publishArtifact(catalog, packagePath, filename, replacement, backup);
        if (!error.isEmpty()) {
            reply({}, error);
            return;
        }
        QJsonObject result{{"filename", filename}};
        if (!backup.isEmpty())
            result.insert("backupPath", backup);
        reply(result, {});
    }, Qt::SingleShotConnection);
    task->start();
}


void fetchAndInstall(const Catalog& catalog, const QString& project, const QString& selected, bool acknowledge, QObject* context,
                     Reply reply, std::optional<Source> replacement = {})
{
    const QPointer guardedContext(context);
    fetchVersions(catalog, project, context,
        [catalog, selected, acknowledge, guardedContext, replacement = std::move(replacement), reply = std::move(reply)]
        (QList<IndexedVersion> versions, QString error) mutable {
            if (!error.isEmpty()) {
                reply({}, error);
                return;
            }
            const auto match = std::ranges::find_if(versions, [&selected](const IndexedVersion& item) {
                return item.fileId.toString() == selected;
            });
            if (match == versions.cend()) {
                reply({}, tr("That file version is no longer compatible or available."));
            } else if (!requiredDependencies(*match).isEmpty() && !acknowledge) {
                reply({}, tr("Confirm that you will manage this version’s required dependencies."));
            } else if (guardedContext) {
                downloadArtifact(catalog, *match, guardedContext.data(), std::move(reply), std::move(replacement));
            }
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
    const bool replace = action == "replace";
    const bool install = action == "install" || replace;
    const auto fileId = params.value("fileId");
    const auto source = params.value("source");
    const bool identify = !fileId.isUndefined();
    const auto project = params.value("projectId");
    const auto version = params.value("versionId");
    const auto acknowledge = params.value("acknowledgeDependencies");
    if ((!action.isUndefined() && !install) || (!project.isUndefined() && !validId(project.toString())) ||
        (!acknowledge.isUndefined() && !acknowledge.isBool()) ||
        (install && (!validId(project.toString()) || !validId(version.toString()))) ||
        (!install && (!version.isUndefined() || !acknowledge.isUndefined())) ||
        (replace ? !source.isObject() : !source.isUndefined()) || (identify && (install || !project.isUndefined() || !artifactName(enabledName(fileId.toString()), type)))) {
        reply({}, tr("Invalid Modrinth project or version request."));
        return;
    }

    Catalog catalog;
    catalog.type = type;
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
    if (install && destinationParts(catalog).isEmpty()) {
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
                                                  requestedVersion = version.toString(), confirmed = acknowledge.toBool(), guardedContext,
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
                fetchAndInstall(catalog, projectId, requestedVersion, confirmed, guardedContext.data(), std::move(reply), Source{filename, sha512});
        });
        return;
    }

    if (install) {
        fetchAndInstall(catalog, project.toString(), version.toString(), acknowledge.toBool(), context, std::move(reply));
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

    fetchVersions(catalog, project.toString(), context, [reply = std::move(reply)](QList<IndexedVersion> versions, QString error) {
        if (!error.isEmpty()) {
            reply({}, error);
            return;
        }
        QJsonArray result;
        for (const auto& item : versions) {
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

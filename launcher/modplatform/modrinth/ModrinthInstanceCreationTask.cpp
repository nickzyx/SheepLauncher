#include "ModrinthInstanceCreationTask.h"

#include "Application.h"
#include "FileSystem.h"
#include "InstanceList.h"
#include "Json.h"

#include "QObjectPtr.h"
#include "minecraft/MinecraftInstance.h"
#include "minecraft/PackProfile.h"

#include "minecraft/mod/Mod.h"
#include "modplatform/EnsureMetadataTask.h"
#include "modplatform/helpers/OverrideUtils.h"

#include "net/ChecksumValidator.h"

#include "net/ApiRequest.h"
#include "net/NetJob.h"

#include "modplatform/ModIndex.h"
#include "settings/INISettingsObject.h"

#include "ui/dialogs/CustomMessageBox.h"
#include "ui/dialogs/UntrustedModsDialog.h"
#include "ui/pages/modplatform/OptionalModDialog.h"

#include <QAbstractButton>
#include <QDirListing>
#include <QFileInfo>
#include <QHash>
#include <QPointer>
#include <QTemporaryDir>
#include <vector>

namespace {

bool isSavePath(const QString& path)
{
    return path.section('/', 0, 0).compare("saves", Qt::CaseInsensitive) == 0;
}

bool safePackPath(const QString& path)
{
    return !path.isEmpty() && !QDir::isAbsolutePath(path) && QDir::cleanPath(path) == path &&
           path != ".." && !path.startsWith("../") && path != "." && !path.contains('\\');
}

bool regularContents(const QString& path)
{
    using Flag = QDirListing::IteratorFlag;
    for (const auto& entry : QDirListing(path, Flag::Recursive | Flag::IncludeHidden)) {
        const auto info = entry.fileInfo();
        if (info.isSymLink() || (!info.isFile() && !info.isDir()))
            return false;
    }
    return true;
}

}  // namespace

bool ModrinthCreationTask::abort()
{
    if (!canAbort()) {
        return false;
    }

    if (m_task) {
        m_task->abort();
    }
    return InstanceTask::abort();
}

void ModrinthCreationTask::executeTask()
{
    const bool headlessUpdate = !m_expectedUpdateManifest.isEmpty();
    if (APPLICATION->isHeadless() && !headlessUpdate) {
        createInstance();
        return;
    }
    auto* instanceList = APPLICATION->instances();

    // FIXME: How to handle situations when there's more than one install already for a given modpack?
    BaseInstance* inst = nullptr;
    if (auto originalId = originalInstanceID(); !originalId.isEmpty()) {
        inst = instanceList->getInstanceById(originalId);
        if (!inst || inst->isRunning()) {
            emitFailed(tr("The instance is unavailable or running."));
            return;
        }
    } else {
        inst = instanceList->getInstanceByManagedName(originalName());

        if (!inst) {
            inst = instanceList->getInstanceById(originalName());

            if (!inst) {
                createInstance();
                return;
            }
        }
    }

    QString indexPath = FS::PathCombine(m_stagingPath, "modrinth.index.json");
    if (headlessUpdate) {
        QFile index(indexPath);
        if (!index.open(QIODevice::ReadOnly) ||
            QCryptographicHash::hash(index.readAll(), QCryptographicHash::Sha256).toHex() != m_expectedUpdateManifest) {
            emitFailed(tr("The selected pack changed. Choose it again."));
            return;
        }
        if (!regularContents(m_stagingPath)) {
            emitFailed(tr("The archive contains links or special files."));
            return;
        }
        for (const auto& path : { QString("instance.cfg"), QString("mmc-pack.json"), QString("mrpack"),
                                  QFileInfo(inst->gameRoot()).fileName() }) {
            if (QFileInfo::exists(FS::PathCombine(m_stagingPath, path))) {
                emitFailed(tr("The archive contains an unexpected instance file: %1").arg(path));
                return;
            }
        }
    }
    if (!parseManifest(indexPath, m_files, true, false)) {
        return;
    }

    auto versionName = inst->getManagedPackVersionName();
    m_rootPath = QFileInfo(inst->gameRoot()).fileName();
    auto versionStr = !versionName.isEmpty() ? tr(" (version %1)").arg(versionName) : "";

    if (!headlessUpdate && shouldConfirmUpdate()) {
        auto shouldUpdate = askIfShouldUpdate(m_parent, versionStr);
        if (shouldUpdate == ShouldUpdate::SkipUpdating) {
            createInstance();
            return;
        }
        if (shouldUpdate == ShouldUpdate::Cancel) {
            emitAborted();
            return;
        }
    }

    // Remove repeated files, we don't need to download them!
    QDir oldInstDir(inst->instanceRoot());

    QString oldIndexFolder(FS::PathCombine(oldInstDir.absolutePath(), "mrpack"));

    QString oldIndexPath(FS::PathCombine(oldIndexFolder, "modrinth.index.json"));
    QFileInfo oldIndexFile(oldIndexPath);
    if (oldIndexFile.exists()) {
        std::vector<File> oldFiles;
        if (!parseManifest(oldIndexPath, oldFiles, false, false))
            return;

        // Let's remove all duplicated, identical resources!
        for (auto filesIterator = m_files.begin(); filesIterator != m_files.end();) {
            const auto& file = *filesIterator;
            bool erased = false;

            for (auto oldFilesIterator = oldFiles.begin(); oldFilesIterator != oldFiles.end();) {
                const auto& oldFile = *oldFilesIterator;

                if (oldFile.hash != file.hash || (headlessUpdate && oldFile.path != file.path)) {
                    ++oldFilesIterator;
                    continue;
                }
                if (headlessUpdate) {
                    const auto oldPath = FS::PathCombine(inst->gameRoot(), oldFile.path);
                    auto alternatePath = oldPath.endsWith(".disabled") ? oldPath.chopped(9) : oldPath + ".disabled";
                    if (!QFileInfo::exists(oldPath) && !QFileInfo::exists(alternatePath)) {
                        ++oldFilesIterator;
                        continue;
                    }
                }
                qDebug() << "Removed file at" << file.path << "from list of downloads";
                filesIterator = m_files.erase(filesIterator);
                oldFiles.erase(oldFilesIterator);
                erased = true;
                break;
            }

            if (!erased) {
                ++filesIterator;
            }
        }

        QDir oldMinecraftDir(headlessUpdate ? QDir(m_stagingPath).filePath(m_rootPath) : inst->gameRoot());
        auto scheduleRemoval = [this, &oldMinecraftDir, headlessUpdate](const QString& path, bool disabled = false) {
            if (headlessUpdate && (!safePackPath(path) || isSavePath(path)))
                return;
            scheduleToDelete(m_parent, oldMinecraftDir, path, disabled);
        };

        // Some files were removed from the old version, and some will be downloaded in an updated version,
        // so we're fine removing them!
        if (!oldFiles.empty()) {
            for (const auto& file : oldFiles) {
                scheduleRemoval(file.path, true);
            }
        }

        // We will remove all the previous overrides, to prevent duplicate files!
        // TODO: Currently 'overrides' will always override the stuff on update. How do we preserve unchanged overrides?
        // FIXME: We may want to do something about disabled mods.
        auto oldOverrides = Override::readOverrides("overrides", oldIndexFolder);
        for (const auto& entry : oldOverrides) {
            scheduleRemoval(entry);
        }

        auto oldClientOverrides = Override::readOverrides("client-overrides", oldIndexFolder);
        for (const auto& entry : oldClientOverrides) {
            scheduleRemoval(entry);
        }
    } else {
        if (headlessUpdate) {
            emitFailed(tr("The installed pack index is missing."));
            return;
        }
        // We don't have an old index file, so we may duplicate stuff!
        auto* dialog = CustomMessageBox::selectable(m_parent, tr("No index file."),
                                                    tr("We couldn't find a suitable index file for the older version. This may cause some "
                                                       "of the files to be duplicated. Do you want to continue?"),
                                                    QMessageBox::Warning, QMessageBox::Ok | QMessageBox::Cancel);

        if (dialog->exec() == QDialog::DialogCode::Rejected) {
            emitAborted();
            return;
        }
    }

    setOverride(true, inst->id());
    qDebug() << "Will override instance!";

    m_oldInstance = inst;

    // We let it go through the createInstance() stage, just with a couple modifications for updating
    createInstance();
}

// https://docs.modrinth.com/docs/modpacks/format_definition/
void ModrinthCreationTask::createInstance()
{
    const auto indexPath = FS::PathCombine(m_stagingPath, "modrinth.index.json");
    if (m_minecraftVersion.isEmpty() && !parseManifest(indexPath, m_files, true, modrinthPrompt || !APPLICATION->isHeadless())) {
        return;
    }
    if (m_optionalFiles.empty()) {
        applyOverrides();
        return;
    }

    QStringList paths;
    for (const auto& file : m_optionalFiles) {
        paths.append(file.path);
    }
    modrinthPrompt(PackDecision::OptionalMods, paths, [self = QPointer(this)](const std::optional<QStringList>& selected) {
        if (!self || !self->isRunning()) {
            return;
        }
        if (!selected) {
            self->emitAborted();
            return;
        }
        for (auto& file : self->m_optionalFiles) {
            file.required = selected->contains(file.path);
            if (!file.required) {
                file.path += ".disabled";
            }
            self->m_files.push_back(std::move(file));
        }
        self->m_optionalFiles.clear();
        self->applyOverrides();
    });
}

void ModrinthCreationTask::applyOverrides()
{
    const auto parentFolder = FS::PathCombine(m_stagingPath, "mrpack");
    const auto indexPath = FS::PathCombine(m_stagingPath, "modrinth.index.json");
    // Keep index file in case we need it some other time (like when changing versions)
    QString newIndexPlace(FS::PathCombine(parentFolder, "modrinth.index.json"));
    FS::ensureFilePathExists(newIndexPlace);
    if (!FS::move(indexPath, newIndexPlace)) {
        emitFailed(tr("Could not save the pack index."));
        return;
    }

    auto mcPath = FS::PathCombine(m_stagingPath, m_rootPath);

    auto overridePath = FS::PathCombine(m_stagingPath, "overrides");
    if (QFile::exists(overridePath)) {
        // Create a list of overrides in "overrides.txt" inside mrpack/
        Override::createOverrides("overrides", parentFolder, overridePath);

        // Apply the overrides
        if (!FS::move(overridePath, mcPath)) {
            emitFailed(tr("Could not rename the overrides folder:\n") + "overrides");
            return;
        }
    }

    // Do client overrides
    auto clientOverridePath = FS::PathCombine(m_stagingPath, "client-overrides");
    if (QFile::exists(clientOverridePath)) {
        // Create a list of overrides in "client-overrides.txt" inside mrpack/
        Override::createOverrides("client-overrides", parentFolder, clientOverridePath);

        // Apply the overrides
        if (!FS::overrideFolder(mcPath, clientOverridePath)) {
            emitFailed(tr("Could not rename the client overrides folder:\n") + "client overrides");
            return;
        }
    }

    if (!m_expectedUpdateManifest.isEmpty()) {
        // A pack update cannot overwrite an existing world, including on case-insensitive volumes.
        for (const auto& entry : QDirListing(mcPath)) {
            if (isSavePath(entry.fileName()) && !FS::deletePath(entry.absoluteFilePath())) {
                emitFailed(tr("Could not remove saves bundled with the update."));
                return;
            }
        }
        std::erase_if(m_files, [](const File& file) { return isSavePath(file.path); });
    }

    if (checkUntrustedMods()) {
        installFiles();
    }
}

void ModrinthCreationTask::installFiles()
{
    QString configPath = FS::PathCombine(m_stagingPath, "instance.cfg");
    auto instanceSettings = std::make_unique<INISettingsObject>(configPath);
    m_newInstance = std::make_unique<MinecraftInstance>(m_globalSettings, std::move(instanceSettings), m_stagingPath);

    auto* components = m_newInstance->getPackProfile();
    components->buildingFromScratch();
    components->setComponentVersion("net.minecraft", m_minecraftVersion, true);

    QString preferredLoader;
    for (const auto& [loader, version] : m_loaderVersions) {
        const auto componentId = loader.componentId();
        if (!componentId.has_value()) {
            logWarning(tr("Cannot install unsupported loader: %1").arg(loader.displayName()));
            continue;
        }

        components->setComponentVersion(componentId.value(), version);
        preferredLoader = loader.toString();
    }

    if (m_instIcon != "default") {
        m_newInstance->setIconKey(m_instIcon);
    } else if (!m_managedId.isEmpty()) {
        m_newInstance->setIconKey("modrinth");
    }

    setManagedPack(m_newInstance.get());

    m_newInstance->setName(name());
    m_newInstance->saveNow();

    auto downloadMods = makeShared<NetJob>(tr("Mod Download Modrinth"), APPLICATION->network());

    auto rootModpackPath = FS::PathCombine(m_stagingPath, m_rootPath);
    auto rootModpackUrl = QUrl::fromLocalFile(rootModpackPath);
    // TODO make this work with other sorts of resource
    for (auto& file : m_files) {
        auto fileName = file.path;
        fileName = FS::RemoveInvalidPathChars(fileName);
        auto filePath = FS::PathCombine(rootModpackPath, fileName);
        if (!rootModpackUrl.isParentOf(QUrl::fromLocalFile(filePath))) {
            // This means we somehow got out of the root folder, so abort here to prevent exploits
            emitFailed(
                tr("One of the files has a path that leads to an arbitrary location (%1). This is a security risk and isn't allowed.")
                    .arg(fileName));
            return;
        }
        if (fileName.startsWith("mods/")) {
            auto* mod = new Mod(filePath);
            ModDetails d;
            d.mod_id = filePath;
            mod->setDetails(d);
            m_resources.insert(file.hash.toHex(), mod);
        }
        if (file.downloads.empty()) {
            emitFailed(tr("The file '%1' is missing a download link. This is invalid in the pack format.").arg(fileName));
            return;
        }
        qDebug() << "Downloading pack file" << fileName;

        Net::ModrinthDownloadMeta meta{ .reason = m_oldInstance.has_value() ? "update" : "modpack",
                                        .gameVersion = m_minecraftVersion,
                                        .loader = preferredLoader,
                                        .dependentOn = !m_managedId.isEmpty() ? m_managedVersionId : "" };

        QUrl downloadUrl = file.downloads.dequeue();
        auto dl = Net::ApiRequest::makeFile(downloadUrl, filePath, Net::Request::Option::NoOptions, meta);
        dl->addValidator(new Net::ChecksumValidator(file.hashAlgorithm, file.hash));
        downloadMods->addNetAction(dl);
        if (!file.downloads.empty()) {
            // FIXME: This really needs to be put into a ConcurrentTask of
            // MultipleOptionsTask's , once those exist :)
            auto param = dl.toWeakRef();
            connect(dl.get(), &Task::failed, dl.get(), [&file, filePath, param, downloadMods, meta] {
                QUrl fallbackUrl = file.downloads.dequeue();
                auto ndl = Net::ApiRequest::makeFile(fallbackUrl, filePath, Net::Request::Option::NoOptions, meta);
                ndl->addValidator(new Net::ChecksumValidator(file.hashAlgorithm, file.hash));
                downloadMods->addNetAction(ndl);
                if (auto shared = param.lock()) {
                    shared->succeeded();
                }
            });
        }
    }

    connect(downloadMods.get(), &NetJob::succeeded, this, &ModrinthCreationTask::ensureMetaLoop);
    connect(downloadMods.get(), &NetJob::failed, this, &ModrinthCreationTask::emitFailed);
    connect(downloadMods.get(), &NetJob::aborted, this, &ModrinthCreationTask::emitAborted);
    connect(downloadMods.get(), &NetJob::progress, this, [this](qint64 current, qint64 total) {
        setDetails(tr("%1 out of %2 complete").arg(current).arg(total));
        setProgress(current, total);
    });
    connect(downloadMods.get(), &NetJob::stepProgress, this, &ModrinthCreationTask::propagateStepProgress);

    setStatus(tr("Downloading mods..."));
    m_task = downloadMods;
    setAbortable(true);
    downloadMods->start();
}

Result<ModrinthCreationTask::ManifestHeader> ModrinthCreationTask::manifestHeader(const QJsonObject& index)
{
    TRY_INTO(const auto& formatVersion, Json::requireInteger(index, "formatVersion", "modrinth.index.json"))
    if (formatVersion != 1)
        return std::unexpected(QString("Unknown format version: %1").arg(formatVersion));
    TRY_INTO(const auto& game, Json::requireString(index, "game", "modrinth.index.json"))
    if (game != "minecraft")
        return std::unexpected("Unknown game: " + game);
    return ManifestHeader{ index.value("name").toString(), index.value("versionId").toString() };
}

bool ModrinthCreationTask::parseManifest(const QString& indexPath, std::vector<File>& files, bool setInternalData, bool showOptionalDialog)
{
    std::vector<File> optionalFiles;
    auto parse = [this, &indexPath, &setInternalData, &files, &optionalFiles] -> Result<> {
        TRY_INTO(const auto& obj, Json::requireObject(indexPath, "modrinth.index.json"))
        TRY_INTO(const auto& header, manifestHeader(obj))

        if (setInternalData) {
            if (m_managedVersionId.isEmpty() && !APPLICATION->isHeadless()) {
                m_managedVersionId = header.versionId;
            }
            m_managedName = header.name;
            m_manifestVersion = header.versionId;
        }

        TRY_INTO(const auto& jsonFiles, Json::requireIsArrayOf<QJsonObject>(obj, "files", "modrinth.index.json"))
        for (const auto& modInfo : jsonFiles) {
            File file;
            TRY_INTO(auto path, Json::requireString(modInfo, "path"))
            file.path = path.replace("\\", "/");
            if (!m_expectedUpdateManifest.isEmpty() &&
                (!safePackPath(file.path) || file.path != FS::RemoveInvalidPathChars(file.path))) {
                return std::unexpected(tr("Invalid file path in pack index: %1").arg(file.path));
            }

            auto env = modInfo["env"].toObject();
            // 'env' field is optional
            if (!env.isEmpty()) {
                QString support = env["client"].toString("unsupported");
                if (support == "unsupported") {
                    continue;
                }
                if (support == "optional") {
                    file.required = false;
                }
            }

            TRY_INTO(file.hash, Json::requireObject(modInfo, "hashes")
                                    .and_then([](const auto& v) { return Json::requireString(v, "sha512"); })
                                    .and_then([](const auto& v) -> Result<QByteArray> { return QByteArray::fromHex(v.toLatin1()); }))
            file.hashAlgorithm = QCryptographicHash::Sha512;

            // Do not use requireUrl, which uses StrictMode, instead use QUrl's default TolerantMode
            // (as Modrinth seems to incorrectly handle spaces)

            auto downloadArr = modInfo["downloads"].toArray();
            for (auto download : downloadArr) {
                bool isLast = download.toString() == downloadArr.last().toString();

                auto downloadUrl = QUrl(download.toString());

                if (APPLICATION->isHeadless() && downloadUrl.isValid() &&
                    ((downloadUrl.scheme() != "https" && downloadUrl.scheme() != "http") || downloadUrl.host().isEmpty() ||
                     !downloadUrl.userInfo().isEmpty())) {
                    return std::unexpected(tr("Invalid network download for %1.").arg(file.path));
                }
                if (!downloadUrl.isValid()) {
                    qDebug() << QString("Download URL (%1) for %2 is not a correctly formatted URL").arg(downloadUrl.toString(), file.path);
                    if (isLast && file.downloads.isEmpty()) {
                        return std::unexpected(tr("Download URL for %1 is not a correctly formatted URL").arg(file.path));
                    }
                } else {
                    file.downloads.push_back(downloadUrl);
                }
            }

            (file.required ? files : optionalFiles).push_back(file);
        }

        if (setInternalData) {
            TRY_INTO(const auto& dependencies, Json::requireObject(obj, "dependencies", "modrinth.index.json"))
            for (auto it = dependencies.begin(), end = dependencies.end(); it != end; ++it) {
                QString name = it.key();

                if (name == "minecraft") {
                    TRY_INTO(m_minecraftVersion, Json::requireString(*it, "Minecraft version"))
                    continue;
                }

                // NOTE: for some reason Modrinth sometimes uses a loader suffix unlike with filters
                // hell yeah let's just indiscriminately remove this prefix
                const QString optionalSuffix = "-loader";
                if (name.endsWith(optionalSuffix)) {
                    name.chop(optionalSuffix.size());
                }
                const auto modLoader = ModLoaderType::fromString(name);
                if (!modLoader.isValid()) {
                    return std::unexpected(tr("Dependency '%1' is not recognized").arg(it.key()));
                }

                TRY_INTO(const auto& loaderVersion, Json::requireString(*it, modLoader.displayName() + " version"));
                m_loaderVersions.append({ modLoader, loaderVersion });
            }
            if (m_minecraftVersion.isEmpty())
                return std::unexpected(tr("The pack index is missing a Minecraft version."));
        }
        return {};
    };
    if (auto res = parse(); !res) {
        emitFailed(tr("Could not understand pack index:\n") + res.error());
        return false;
    }
    if (!optionalFiles.empty()) {
        if (showOptionalDialog && modrinthPrompt) {
            m_optionalFiles = std::move(optionalFiles);
        } else if (showOptionalDialog) {
            QStringList oFiles;
            for (const auto& file : optionalFiles) {
                oFiles.push_back(file.path);
            }
            OptionalModDialog optionalModDialog(m_parent, oFiles);
            if (optionalModDialog.exec() == QDialog::Rejected) {
                emitAborted();
                return false;
            }

            auto selectedMods = optionalModDialog.getResult();
            for (auto file : optionalFiles) {
                if (selectedMods.contains(file.path)) {
                    file.required = true;
                } else {
                    file.path += ".disabled";
                }
                files.push_back(file);
            }
        } else {
            for (auto file : optionalFiles) {
                file.path += ".disabled";
                files.push_back(file);
            }
        }
    }

    return true;
}

void ModrinthCreationTask::ensureMetaLoop()
{
    if (m_resources.isEmpty()) {
        finishInstall();
        return;
    }
    const QDir folder = FS::PathCombine(m_newInstance->modsRoot(), ".index");
    auto ensureMetadataTask = makeShared<EnsureMetadataTask>(m_resources, folder, ModPlatform::ResourceProvider::MODRINTH);
    ensureMetadataTask->setUpdateLock(true);
    connect(ensureMetadataTask.get(), &Task::succeeded, this, &ModrinthCreationTask::finishInstall);
    connect(ensureMetadataTask.get(), &Task::failed, this, &ModrinthCreationTask::emitFailed);
    connect(ensureMetadataTask.get(), &Task::aborted, this, &ModrinthCreationTask::emitAborted);
    connect(ensureMetadataTask.get(), &Task::progress, this, [this](qint64 current, qint64 total) {
        setDetails(tr("%1 out of %2 complete").arg(current).arg(total));
        setProgress(current, total);
    });
    connect(ensureMetadataTask.get(), &Task::stepProgress, this, &ModrinthCreationTask::propagateStepProgress);

    ensureMetadataTask->start();
    m_task = ensureMetadataTask;
}

bool ModrinthCreationTask::checkUntrustedMods()
{
    if (m_trustedSource) {
        return true;
    }

    QStringList untrustedMods;

    for (const auto& file : m_files) {
        for (const auto& url : file.downloads) {
            if (url.scheme() != "https" || url.host() != BuildConfig.MODRINTH_DOWNLOAD_HOST) {
                untrustedMods.append(file.path);
                break;
            }
        }
    }

    const bool hasUntrustedDownloads = !untrustedMods.isEmpty();
    const QDir mcDir{ FS::PathCombine(m_stagingPath, m_rootPath) };
    const QString modsPath = mcDir.filePath("mods");
    if (m_bundledModsPolicy != BundledModsPolicy::Allow && QDir(modsPath).exists()) {
        for (const auto& entry :
             QDirListing(modsPath, QDirListing::IteratorFlag::FilesOnly | QDirListing::IteratorFlag::ResolveSymlinks |
                                       QDirListing::IteratorFlag::FollowDirSymlinks | QDirListing::IteratorFlag::Recursive)) {
            untrustedMods.append(mcDir.relativeFilePath(entry.absoluteFilePath()));
        }
    }

    if (untrustedMods.empty()) {
        return true;
    }

    if (modrinthPrompt) {
        modrinthPrompt(PackDecision::Trust, untrustedMods, [self = QPointer(this)](const std::optional<QStringList>& consent) {
            if (!self || !self->isRunning()) {
                return;
            }
            if (consent) {
                self->installFiles();
            } else {
                self->emitAborted();
            }
        });
        return false;
    }

    if (APPLICATION->isHeadless()) {
        if (!hasUntrustedDownloads && m_bundledModsPolicy == BundledModsPolicy::RequireConfirmation) {
            emitFailed(QStringLiteral("BUNDLED_MODS_CONFIRMATION_REQUIRED"));
        } else {
            emitFailed(tr("This pack contains bundled mods or downloads outside Modrinth that need review."));
        }
        return false;
    }

    UntrustedModsDialog dialog{ untrustedMods, m_parent };
    if (dialog.exec() == QDialog::Accepted) {
        return true;
    }
    emitAborted();
    return false;
}

ModrinthCreationTask::ModrinthCreationTask(const QString& stagingPath,
                                           bool trustedSource,
                                           SettingsObject* globalSettings,
                                           QWidget* parent,
                                           QString id,
                                           QString versionId,
                                           QString originalInstanceId)
    : m_parent(parent), m_trustedSource(trustedSource), m_managedId(std::move(id)), m_managedVersionId(std::move(versionId))
{
    setStagingPath(stagingPath);
    setParentSettings(globalSettings);

    m_originalInstanceId = std::move(originalInstanceId);
}

ModrinthCreationTask::~ModrinthCreationTask()
{
    for (auto* resource : m_resources) {
        delete resource;
    }
    m_resources.clear();
}

void ModrinthCreationTask::setManagedPack(BaseInstance* instance)
{
    // Don't add managed info to packs without an ID (most likely imported from ZIP)
    if (APPLICATION->isHeadless()) {
        instance->setManagedPack("modrinth", m_managedId, m_managedName, m_managedVersionId, m_manifestVersion);
    } else if (!m_managedId.isEmpty()) {
        instance->setManagedPack("modrinth", m_managedId, m_managedName, m_managedVersionId, version());
    } else {
        instance->setManagedPack("modrinth", "", name(), "", "");
    }
}

void ModrinthCreationTask::prepareHeadlessReplacement()
{
    setAbortable(false);
    setStatus(tr("Preparing updated instance…"));
    auto* original = APPLICATION->instances()->getInstanceById(originalInstanceID());
    if (!original || original->isRunning() || !regularContents(original->instanceRoot())) {
        emitFailed(tr("The instance is unavailable, running, or contains links or special files."));
        return;
    }
    original->saveNow();

    QTemporaryDir replacement(FS::PathCombine(m_stagingPath, "replacement-XXXXXX"));
    if (!replacement.isValid() || !FS::overrideFolder(replacement.path(), original->instanceRoot())) {
        emitFailed(tr("Could not stage a copy of the instance."));
        return;
    }

    const auto stagedGame = FS::PathCombine(m_stagingPath, m_rootPath);
    const auto updatedGame = FS::PathCombine(replacement.path(), m_rootPath);
    const QDir stagedGameDir(stagedGame);
    for (const auto& path : m_filesToRemove) {
        const auto target = FS::PathCombine(updatedGame, stagedGameDir.relativeFilePath(path));
        if (QFileInfo(target).isFile() && !QFile::remove(target)) {
            emitFailed(tr("Could not replace a file from the installed modpack."));
            return;
        }
    }

    const auto newIndexFolder = FS::PathCombine(m_stagingPath, "mrpack");
    const auto oldIndexFolder = FS::PathCombine(replacement.path(), "mrpack");
    const auto currentProfile = FS::PathCombine(replacement.path(), "mmc-pack.json");
    if ((QFileInfo::exists(stagedGame) && !FS::overrideFolder(updatedGame, stagedGame)) ||
        !FS::deletePath(oldIndexFolder) || !FS::move(newIndexFolder, oldIndexFolder) ||
        (QFileInfo::exists(currentProfile) && !QFile::remove(currentProfile)) ||
        !QFile::copy(FS::PathCombine(m_stagingPath, "mmc-pack.json"), currentProfile)) {
        emitFailed(tr("Could not assemble the updated modpack."));
        return;
    }

    const auto settingsPath = FS::PathCombine(replacement.path(), "instance.cfg");
    MinecraftInstance updated(m_globalSettings, std::make_unique<INISettingsObject>(settingsPath), replacement.path());
    setManagedPack(&updated);

    m_replacementPath = replacement.path();
    replacement.setAutoRemove(false);
    emitSucceeded();
}

void ModrinthCreationTask::finishInstall()
{
    if (!m_expectedUpdateManifest.isEmpty()) {
        prepareHeadlessReplacement();
        return;
    }
    // Update information of the already installed instance, if any.
    if (m_oldInstance) {
        setAbortable(false);
        auto* inst = *m_oldInstance;

        // Only change the name if it didn't use a custom name, so that the previous custom name
        // is preserved, but if we're using the original one, we update the version string.
        // NOTE: This needs to come before the setManagedPack call!
        if (inst->name().contains(inst->getManagedPackVersionName()) && inst->name() != name()) {
            if (askForChangingInstanceName(m_parent, inst->name(), name()) == InstanceNameChange::ShouldChange) {
                inst->setName(name());
            }
        }

        setManagedPack(*m_oldInstance);
    }

    if (shouldOverride()) {
        bool deleteFailed = false;

        setAbortable(false);
        setStatus(tr("Removing old conflicting files..."));
        qDebug() << "Removing old files";

        for (const QString& path : m_filesToRemove) {
            if (!QFile::exists(path)) {
                continue;
            }

            qDebug() << "Removing" << path;

            if (!QFile::remove(path)) {
                qCritical() << "Could not remove" << path;
                deleteFailed = true;
            }
        }

        if (deleteFailed) {
            emitFailed(tr("Failed to remove old conflicting files."));
            return;
        }
    }
    downloadFiles(m_newInstance.get());
}

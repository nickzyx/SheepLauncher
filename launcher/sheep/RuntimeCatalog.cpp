// SPDX-License-Identifier: GPL-3.0-only

#include "RuntimeCatalog.h"

#include <QDateTime>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QJsonArray>
#include <QSet>
#include <QTemporaryDir>
#include <algorithm>
#include <optional>
#include <utility>

#include "Application.h"
#include "BuildConfig.h"
#include "FileSystem.h"
#include "JavaCommon.h"
#include "Json.h"
#include "SysInfo.h"
#include "java/JavaCatalog.h"
#include "java/JavaChecker.h"
#include "java/JavaInstallList.h"
#include "java/JavaUtils.h"
#include "java/download/ArchiveDownloadTask.h"
#include "java/download/ManifestDownloadTask.h"
#ifdef Q_OS_MACOS
#include "java/download/SymlinkTask.h"
#endif
#include "meta/Index.h"
#include "minecraft/MinecraftInstance.h"
#include "minecraft/PackProfile.h"
#include "settings/SettingsObject.h"
#include "ui/java/VersionList.h"

namespace Sheep {
namespace {

QJsonObject versionResult(const Meta::VersionList& list)
{
    auto versions = list.versions();
    std::ranges::stable_sort(versions, [](const auto& left, const auto& right) { return left->rawTime() > right->rawTime(); });

    QJsonArray result;
    for (const auto& version : versions) {
        // Looking up an individual component can create an entry before its metadata loads.
        if (!version->version().isEmpty() && !version->type().isEmpty()) {
            QJsonObject entry{
                { "id", version->version() },
                { "type", version->type() },
                { "releaseTime", version->time().toUTC().toString(Qt::ISODate) },
            };
            if (version->isRecommended()) {
                entry.insert("recommended", true);
            }
            result.append(entry);
        }
    }
    return { { "versions", result } };
}

bool isJavaExecutable(const QFileInfo& file)
{
#ifdef Q_OS_MACOS
    // Apple's compatibility shims can open the Java installation dialog.
    const auto canonicalPath = file.canonicalFilePath();
    if (canonicalPath == "/usr/bin/java" || canonicalPath.startsWith("/System/Library/Frameworks/JavaVM.framework/")) {
        return false;
    }
#endif
    return file.isFile() && file.isExecutable();
}

void saveJavaSelection(const QString& path, const JavaChecker::Result& details, bool preserveAutomatic)
{
    auto* settings = APPLICATION->settings();
    const SettingsObject::Lock lock(settings);
    settings->set("JavaPath", path);
    if (!preserveAutomatic) {
        settings->set("AutomaticJavaSwitch", path.isEmpty());
    }
    settings->set("JavaVersion", details.javaVersion.toString());
    settings->set("JavaArchitecture", details.mojangPlatform);
    settings->set("JavaRealArchitecture", details.realPlatform);
    settings->set("JavaVendor", details.javaVendor);
    settings->reset("JavaSignature");
}

QString installationId(const QString& executable)
{
    const auto directory = QFileInfo(APPLICATION->javaPath()).canonicalFilePath();
    if (directory.isEmpty()) {
        return {};
    }
    const QDir root(directory);
    const auto path = QFileInfo(executable).canonicalFilePath();
    if (path.isEmpty()) {
        return {};
    }
    const auto relative = root.relativeFilePath(path);
    if (QDir::isAbsolutePath(relative) || relative.startsWith("../")) {
        return {};
    }
    const auto id = relative.section(u'/', 0, 0);
    const QFileInfo installation(root.filePath(id));
    return installation.isDir() && !installation.isSymLink() ? id : QString{};
}

// Filter unsafe executables before Prism starts any checker processes.
class HeadlessJavaList final : public JavaInstallList {
   public:
    explicit HeadlessJavaList(bool managed) : JavaInstallList(nullptr, managed) {}

    QStringList candidatePaths() const override
    {
        QSet<QString> seen;
        QStringList paths;
        for (const auto& path : JavaInstallList::candidatePaths()) {
            const QFileInfo executable(FS::ResolveExecutable(path));
            if (!isJavaExecutable(executable) || seen.contains(executable.canonicalFilePath()) ||
                (m_only_managed_versions && installationId(executable.absoluteFilePath()).isEmpty())) {
                continue;
            }
            seen.insert(executable.canonicalFilePath());
            paths.append(executable.absoluteFilePath());
        }
        return paths;
    }
};

bool safeInstallationId(const QString& id)
{
    return !id.isEmpty() && !id.startsWith(u'.') && id != ".." && !id.contains(u'/') && !id.contains(u'\\') && !id.contains(QChar::Null);
}

// A user-selected Java directory can contain installations managed by other
// applications. Only delete Sheep downloads or runtimes in our own java folder.
bool removableInstallation(const QString& id)
{
    const QDir root(APPLICATION->javaPath());
    const QFileInfo path(root.filePath(id));
    if (!safeInstallationId(id) || path.isSymLink() || !path.isDir()) {
        return false;
    }
    return root.canonicalPath() == QDir::current().canonicalPath() + "/java" ||
           QFileInfo(QDir(path.filePath()).filePath(".sheep-installed")).isFile();
}

bool knownProvider(const QString& provider)
{
    return std::ranges::contains(Java::providers(), provider, &Java::Provider::uid);
}

QJsonArray majorNumbers(const QList<int>& majors)
{
    QJsonArray result;
    for (const int major : majors) {
        result.append(major);
    }
    return result;
}

QJsonArray pinRows(const Meta::VersionList& versions)
{
    const auto pins = Json::toMap(APPLICATION->settings()->get("PinnedJavaPaths").toString());
    return majorNumbers(Java::pinnableMajors(pins, versions));
}

QString downloadId(const Java::Metadata& runtime)
{
    return runtime.m_name + u'|' + runtime.version.toString() + u'|' + runtime.packageType;
}

template <typename F>
void afterLoad(const Task::Ptr& task, QObject* context, F finished)
{
    if (!task || task->isFinished()) {
        finished(task ? task->failReason() : QString{});
        return;
    }
    QObject::connect(
        task.get(), &Task::finished, context,
        [task, finished = std::move(finished)] {
            auto error = task->failReason();
            if (!task->wasSuccessful() && error.isEmpty()) {
                error = QObject::tr("The Java operation did not finish.");
            }
            finished(error);
        },
        Qt::SingleShotConnection);
    if (!task->isRunning()) {
        task->start();
    }
}

}  // namespace

void RuntimeCatalog::versions(Reply reply, bool refresh)
{
    const auto list = APPLICATION->metadataIndex()->get("net.minecraft");
    if (m_versionTask) {
        m_versionReplies.append(std::move(reply));
        return;
    }
    if (!refresh) {
        if (list->status() != Meta::BaseEntity::LoadStatus::NotLoaded) {
            m_lastVersions = versionResult(*list);
        }
        if (!m_lastVersions.isEmpty()) {
            reply(m_lastVersions, {});
            return;
        }
    }

    m_versionReplies.append(std::move(reply));
    // The cached package list is sufficient for browsing. On a fresh cache Prism
    // fetches the parent index as well, so it can verify the package metadata.
    const auto cachedPath = FS::PathCombine("meta", list->localFilename());
    const auto task = !refresh && QFileInfo(cachedPath).isFile() ? list->loadTask(Net::Mode::Offline) : list->getLoadTask(refresh);
    m_versionTask = task;
    connect(
        task.get(), &Task::finished, this,
        [this, list] {
            const auto completed = std::exchange(m_versionTask, Task::Ptr{});
            const auto replies = std::exchange(m_versionReplies, {});
            auto error = completed->wasSuccessful() ? QString{} : completed->failReason();
            if (!completed->wasSuccessful() && error.isEmpty()) {
                error = tr("Sheep could not load the Minecraft version catalog.");
            }
            QJsonObject result;
            if (completed->wasSuccessful()) {
                result = versionResult(*list);
                m_lastVersions = result;
            }
            for (const auto& respond : replies) {
                respond(result, error);
            }
        },
        Qt::SingleShotConnection);
    if (!task->isRunning()) {
        task->start();
    }
}

void RuntimeCatalog::javaList(const Reply& reply)
{
    const auto configured = APPLICATION->settings()->get("JavaPath").toString();
    const auto resolved = FS::ResolveExecutable(configured);
    const auto selected = resolved.isEmpty() ? configured : resolved;
    auto paths = HeadlessJavaList(false).candidatePaths();
    if (!selected.isEmpty()) {
        paths.removeIf([&](const auto& path) { return QFileInfo(path) == QFileInfo(selected); });
        paths.prepend(selected);
    }
    const auto versions = APPLICATION->metadataIndex()->get(Java::mojangUid());
    reply(
        {
            { "paths", QJsonArray::fromStringList(paths) },
            { "selected", selected },
            { "pinnable", pinRows(*versions) },
            { "metadataLoaded", versions->isLoaded() },
        },
        {});
}

void RuntimeCatalog::pinnableJava(Reply reply)
{
    const auto versions = APPLICATION->metadataIndex()->get(Java::mojangUid());
    const auto task = versions->isLoaded() ? Task::Ptr{} : versions->getLoadTask();
    afterLoad(task, this,
              [versions, reply = std::move(reply)](const QString& error) { reply({ { "pinnable", pinRows(*versions) } }, error); });
}

void RuntimeCatalog::selectJava(const QString& path, Reply reply, bool preserveAutomatic)
{
    if (!APPLICATION->isHeadless()) {
        reply({}, tr("Java selection requires the SheepLauncher backend."));
        return;
    }
    if (path.isEmpty()) {
        ++m_javaSelection;
        saveJavaSelection({}, {}, preserveAutomatic);
        reply({}, {});
        return;
    }

    const QFileInfo executable(path);
    if (!executable.isAbsolute() || path.contains(QChar::Null) || !isJavaExecutable(executable)) {
        reply({}, tr("Select an executable Java binary using its absolute path."));
        return;
    }
    if (JavaUtils::getJavaCheckPath().isEmpty()) {
        reply({}, tr("The Java checker is missing from this installation."));
        return;
    }

    const auto generation = ++m_javaSelection;
    const auto absolutePath = executable.absoluteFilePath();
    auto* checker = new JavaChecker(absolutePath, {});
    checker->setParent(this);
    connect(checker, &Task::finished, checker, &QObject::deleteLater);
    connect(
        checker, &JavaChecker::checkFinished, this,
        [this, generation, absolutePath, preserveAutomatic, reply = std::move(reply)](const JavaChecker::Result& result) {
            if (generation != m_javaSelection) {
                reply({}, tr("A newer Java selection replaced this request."));
                return;
            }
            if (result.validity != JavaChecker::Result::Validity::Valid) {
                reply({}, tr("Sheep could not verify the selected Java binary."));
                return;
            }
            saveJavaSelection(absolutePath, result, preserveAutomatic);
            reply({}, {});
        },
        Qt::SingleShotConnection);
    checker->start();
}

void RuntimeCatalog::testJava(const QJsonObject& params, Reply reply)
{
    const auto path = params.value("javaPath");
    const auto args = params.value("jvmArgs");
    const auto minimum = params.value("minMemory").toInt();
    const auto maximum = params.value("maxMemory").toInt();
    if (!path.isString() || path.toString().isEmpty() || path.toString().contains(QChar::Null) || !args.isString() ||
        args.toString().contains(QChar::Null) || args.toString().toUtf8().size() > qsizetype{ 64 } * 1024 || minimum < 8 ||
        maximum > 1048576 || maximum < minimum) {
        reply({}, tr("Enter a Java executable and valid minimum and maximum memory settings."));
        return;
    }
    const QFileInfo executable(FS::ResolveExecutable(path.toString()));
    if (!isJavaExecutable(executable)) {
        reply({}, tr("The selected Java executable could not be found."));
        return;
    }
    if (JavaUtils::getJavaCheckPath().isEmpty()) {
        reply({}, tr("The Java checker is missing from this installation."));
        return;
    }
    if (const auto problem = JavaCommon::jvmArgsError(args.toString()); !problem.isEmpty()) {
        reply({}, problem);
        return;
    }

    auto* checker = new JavaChecker(executable.absoluteFilePath(), args.toString(), minimum, maximum);
    checker->setParent(this);
    connect(checker, &Task::finished, checker, &QObject::deleteLater);
    connect(
        checker, &JavaChecker::checkFinished, this,
        [reply = std::move(reply)](const JavaChecker::Result& result) {
            const auto evidence = result.errorLog.left(4096).trimmed();
            if (result.validity != JavaChecker::Result::Validity::Valid) {
                const auto message = tr("The selected Java executable could not run with these settings.");
                reply({}, evidence.isEmpty() ? message : message + u'\n' + evidence);
                return;
            }
            reply(
                {
                    { "version", result.javaVersion.toString() },
                    { "architecture", result.realPlatform },
                    { "vendor", result.javaVendor },
                    { "warnings", evidence },
                },
                {});
        },
        Qt::SingleShotConnection);
    checker->start();
}

void RuntimeCatalog::detectJava(bool managed, Reply reply)
{
    if (managed && !BuildConfig.JAVA_DOWNLOADER_ENABLED) {
        reply({}, tr("Java downloads are disabled in this build."));
        return;
    }
    if (JavaUtils::getJavaCheckPath().isEmpty()) {
        reply({}, tr("The Java checker is missing from this installation."));
        return;
    }

    const auto list = std::make_shared<HeadlessJavaList>(managed);
    afterLoad(list->getLoadTask(), this, [list, managed, reply = std::move(reply)](const QString& error) {
        QJsonArray result;
        for (int i = 0; i < list->count(); ++i) {
            const auto runtime = std::static_pointer_cast<JavaInstall>(list->at(i));
            const auto installation = managed ? installationId(runtime->path) : QString{};
            if (managed && installation.isEmpty()) {
                continue;
            }
            result.append(QJsonObject{
                { "id", installation },
                { "path", runtime->path },
                { "version", runtime->id.toString() },
                { "removable", managed && removableInstallation(installation) },
                { "major", runtime->id.major() },
                { "architecture", runtime->arch },
                { "is64Bit", runtime->is_64bit },
            });
        }
        reply({ { "installations", result } }, error);
    });
}

void RuntimeCatalog::removeJava(const QString& id, Reply reply)
{
    if (!BuildConfig.JAVA_DOWNLOADER_ENABLED || m_javaDownload) {
        reply({}, tr("Managed Java installations are currently unavailable."));
        return;
    }
    const auto installations = getPrismJavaBundle();
    if (!removableInstallation(id) || !std::ranges::any_of(installations, [&id](const auto& path) {
            return isJavaExecutable(QFileInfo(path)) && installationId(path) == id;
        })) {
        reply({}, tr("The selected installation is no longer in the managed Java directory."));
        return;
    }
    const QString path = QDir(APPLICATION->javaPath()).filePath(id);
    if (!FS::deletePath(path)) {
        reply({}, tr("The selected Java installation could not be removed."));
        return;
    }
    detectJava(true, std::move(reply));
}

void RuntimeCatalog::javaCatalog(const QJsonObject& params, MinecraftInstance* instance, Reply reply)
{
    const auto provider = params.value("provider").toString(Java::mojangUid());
    if (!BuildConfig.JAVA_DOWNLOADER_ENABLED || !knownProvider(provider)) {
        reply({}, tr("Select a supported Java download provider."));
        return;
    }
    const auto package = APPLICATION->metadataIndex()->get(provider);
    const bool refresh = params.value("refresh").toBool();
    const bool global = instance == nullptr;
    const auto load = [this, package, refresh, global, reply = std::move(reply)](const std::optional<QStringList>& recommendations) {
        const auto task = package->isLoaded() && !refresh ? Task::Ptr{} : package->getLoadTask(refresh);
        afterLoad(task, this, [package, global, recommendations, reply](const QString& error) {
            QJsonArray providers;
            for (const auto& entry : Java::providers()) {
                providers.append(QJsonObject{ { "id", entry.uid }, { "key", entry.key }, { "name", entry.name } });
            }
            QJsonObject result{ { "providers", providers }, { "provider", package->uid() } };
            // Keep the other providers selectable even if this one couldn't load.
            if (!error.isEmpty()) {
                result.insert("error", error);
                reply(result, {});
                return;
            }
            result.insert("majors", majorNumbers(Java::availableMajors(*package)));
            if (recommendations) {
                const auto labels = global && package->uid() == Java::mojangUid() ? Java::recommendedMajors(*package) : *recommendations;
                result.insert("recommended", majorNumbers(Java::availableMajors(*package, labels)));
            }
            if (global) {
                result.insert("pinnable", pinRows(*APPLICATION->metadataIndex()->get(Java::mojangUid())));
            }
            reply(result, {});
        });
    };
    if (global) {
        if (provider == Java::mojangUid()) {
            load(QStringList{});
            return;
        }
        const auto versions = APPLICATION->metadataIndex()->get(Java::mojangUid());
        const auto task = versions->isLoaded() ? Task::Ptr{} : versions->getLoadTask();
        afterLoad(task, this, [versions, load](const QString& error) {
            if (!error.isEmpty()) {
                load(std::nullopt);
                return;
            }
            load(Java::recommendedMajors(*versions));
        });
        return;
    }

    // The headless instance editor can open before its pack profile has loaded.
    auto* profile = instance->getPackProfile();
    const QString uid = "net.minecraft";
    const auto version = profile->storedComponentVersion(uid);
    if (const auto component = profile->getComponent(uid)) {
        if (const auto data = component->getVersionFile()) {
            load(Java::recommendedMajors(*data));
            return;
        }
    }
    if (version.isEmpty()) {
        load(QStringList{});
        return;
    }

    const auto list = APPLICATION->metadataIndex()->get(uid);
    const auto task = list->isLoaded() ? Task::Ptr{} : list->getLoadTask();
    afterLoad(task, this, [this, list, version, load](const QString& error) {
        if (!error.isEmpty() || !list->hasVersion(version)) {
            load(std::nullopt);
            return;
        }
        const auto meta = list->getVersion(version);
        const auto task = meta->isLoaded() ? Task::Ptr{} : meta->loadTask();
        afterLoad(task, this, [meta, load](const QString& error) {
            if (!error.isEmpty() || !meta->data()) {
                load(std::nullopt);
                return;
            }
            load(Java::recommendedMajors(*meta->data()));
        });
    });
}

void RuntimeCatalog::javaDownloads(const QJsonObject& params, Reply reply)
{
    const auto provider = params.value("provider").toString();
    if (!BuildConfig.JAVA_DOWNLOADER_ENABLED || !knownProvider(provider)) {
        reply({}, tr("Select a supported Java download provider."));
        return;
    }
    const auto package = APPLICATION->metadataIndex()->get(provider);
    const auto id = QStringLiteral("java%1").arg(params.value("major").toInt());
    if (!package->hasVersion(id)) {
        reply({}, tr("Refresh the Java versions before choosing a download."));
        return;
    }
    const auto selected = package->getVersion(id);
    const auto versions = std::make_shared<Java::VersionList>(selected);
    const bool refresh = params.value("refresh").toBool();
    const auto task = versions->isLoaded() && !refresh ? Task::Ptr{} : versions->getLoadTask(refresh);
    afterLoad(task, this, [versions, reply = std::move(reply)](const QString& error) {
        QJsonArray downloads;
        for (int i = 0; i < versions->count(); ++i) {
            const auto runtime = std::static_pointer_cast<Java::Metadata>(versions->at(i));
            if (safeInstallationId(runtime->m_name) && runtime->downloadType != Java::DownloadType::Unknown) {
                downloads.append(QJsonObject{
                    { "id", downloadId(*runtime) },
                    { "name", runtime->m_name },
                    { "version", runtime->version.toString() },
                    { "type", runtime->packageType },
                    { "released", runtime->releaseTime.date().toString(Qt::ISODate) },
                });
            }
        }
        reply({ { "downloads", downloads } }, error);
    });
}

void RuntimeCatalog::downloadJava(const QJsonObject& params, Reply reply)
{
    const auto provider = params.value("provider").toString();
    const auto major = params.value("major").toInt();
    const auto id = params.value("id").toString();
    const auto includeInstallations = params.value("includeInstallations").toBool(true);
    if (!BuildConfig.JAVA_DOWNLOADER_ENABLED || m_javaDownload || !knownProvider(provider) || major <= 0 || id.isEmpty()) {
        reply({}, tr("Select an available Java download."));
        return;
    }
    const auto version = APPLICATION->metadataIndex()->get(provider)->getVersion(QStringLiteral("java%1").arg(major));
    if (!version || !version->isLoaded()) {
        reply({}, tr("Refresh the Java downloads before installing."));
        return;
    }
    const auto arch = SysInfo::getSupportedJavaArchitecture();
    const auto& runtimes = version->data()->runtimes;
    const auto found = std::ranges::find_if(runtimes, [&arch, &id](const auto& runtime) {
        return !arch.isEmpty() && runtime->runtimeOS == arch && downloadId(*runtime) == id && safeInstallationId(runtime->m_name);
    });
    if (found == runtimes.end()) {
        reply({}, tr("The selected Java download is no longer available."));
        return;
    }
    const auto& runtime = **found;
    const QDir root(APPLICATION->javaPath());
    const auto finalPath = root.absoluteFilePath(runtime.m_name);
    if (QFileInfo::exists(finalPath) || QFileInfo(finalPath).isSymLink()) {
        reply({}, tr("A Java installation with this name already exists."));
        return;
    }
    if (!QDir().mkpath(root.absolutePath())) {
        reply({}, tr("Could not create the managed Java directory."));
        return;
    }
    const auto staging = std::make_shared<QTemporaryDir>(root.absoluteFilePath(".sheep-java-XXXXXX"));
    if (!staging->isValid()) {
        reply({}, tr("Could not create a temporary Java download directory."));
        return;
    }
    const auto temporaryPath = staging->filePath(runtime.m_name);

    Task::Ptr task;
    switch (runtime.downloadType) {
        case Java::DownloadType::Manifest:
            task = makeShared<Java::ManifestDownloadTask>(runtime.url, temporaryPath, runtime.checksumType, runtime.checksumHash);
            break;
        case Java::DownloadType::Archive:
            task = makeShared<Java::ArchiveDownloadTask>(runtime.url, temporaryPath, runtime.checksumType, runtime.checksumHash);
            break;
        case Java::DownloadType::Unknown:
            reply({}, tr("The selected Java download has an unsupported format."));
            return;
    }

    m_javaDownload = true;
    m_javaDownloadId = params.value("operationId").toString();
    m_javaDownloadTask = task;
    afterLoad(task, this,
              [this, task, temporaryPath, finalPath, staging, includeInstallations, reply = std::move(reply)](const QString& error) {
                  m_javaDownloadId.clear();
                  m_javaDownloadTask.reset();
                  if (task->getState() == Task::State::AbortedByUser) {
                      m_javaDownload = false;
                      if (!staging->remove()) {
                          reply({}, tr("Could not remove the canceled Java download."));
                          return;
                      }
                      reply({ { "canceled", true } }, {});
                      return;
                  }
                  if (!error.isEmpty() || !QDir().rename(temporaryPath, finalPath)) {
                      m_javaDownload = false;
                      reply({}, error.isEmpty() ? tr("Could not place Java in the managed Java directory.") : error);
                      return;
                  }
                  auto finish = [this, finalPath, includeInstallations, reply](const QString& error) {
                      m_javaDownload = false;
                      const QFileInfo executable(QDir(finalPath).filePath("bin/java"));
                      if (!error.isEmpty() || !isJavaExecutable(executable) ||
                          installationId(executable.absoluteFilePath()) != QFileInfo(finalPath).fileName()) {
                          FS::deletePath(finalPath);
                          reply({}, error.isEmpty() ? tr("The download did not provide a Java executable.") : error);
                          return;
                      }
                      QFile marker(QDir(finalPath).filePath(".sheep-installed"));
                      if (!marker.open(QIODevice::NewOnly | QIODevice::WriteOnly)) {
                          qWarning() << "Could not mark Java installation as managed";
                      }
                      if (includeInstallations) {
                          detectJava(true, reply);
                          return;
                      }
                      reply({ { "installedPath", executable.absoluteFilePath() } }, {});
                  };
#ifdef Q_OS_MACOS
                  afterLoad(makeShared<Java::SymlinkTask>(finalPath), this, std::move(finish));
#else
                  afterLoad(Task::Ptr{}, this, std::move(finish));
#endif
              });
}

void RuntimeCatalog::cancelJavaDownload(const QString& operationId, const Reply& reply)
{
    const auto task = m_javaDownloadTask;
    if (operationId.isEmpty() || operationId != m_javaDownloadId || !task || !task->isRunning()) {
        reply({}, tr("This Java download is no longer active."));
        return;
    }
    if (!task->canAbort() || !task->abort()) {
        reply({}, tr("The Java download could not be canceled at this stage."));
        return;
    }
    reply({}, {});
}

}  // namespace Sheep

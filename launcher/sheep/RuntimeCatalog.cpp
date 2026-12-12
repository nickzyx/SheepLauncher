// SPDX-License-Identifier: GPL-3.0-only

#include "RuntimeCatalog.h"

#include <QDateTime>
#include <QFileInfo>
#include <QJsonArray>
#include <QSet>
#include <algorithm>
#include <utility>

#include "Application.h"
#include "FileSystem.h"
#include "java/JavaChecker.h"
#include "java/JavaUtils.h"
#include "meta/Index.h"
#include "settings/SettingsObject.h"

namespace Sheep {
namespace {

QJsonObject versionResult(const Meta::VersionList& list)
{
    auto versions = list.versions();
    std::stable_sort(versions.begin(), versions.end(), [](const auto& left, const auto& right) {
        return left->rawTime() > right->rawTime();
    });

    QJsonArray result;
    for (const auto& version : versions) {
        // Looking up an individual component can create an entry before its metadata loads.
        if (!version->version().isEmpty() && !version->type().isEmpty()) {
            QJsonObject entry{
                {"id", version->version()},
                {"type", version->type()},
                {"releaseTime", version->time().toUTC().toString(Qt::ISODate)},
            };
            if (version->isRecommended())
                entry.insert("recommended", true);
            result.append(entry);
        }
    }
    return {{"versions", result}};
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

QJsonObject javaResult()
{
    const auto configuredPath = APPLICATION->settings()->get("JavaPath").toString();
    const auto resolved = FS::ResolveExecutable(configuredPath);
    const auto selected = resolved.isEmpty() ? configuredPath : resolved;
    QSet<QString> seen;
    QStringList paths;
    const auto add = [&paths, &seen](const QString& path) {
        if (path.isEmpty()) {
            return;
        }
        const auto canonical = QFileInfo(path).canonicalFilePath();
        const auto key = canonical.isEmpty() ? path : canonical;
        if (!seen.contains(key)) {
            seen.insert(key);
            paths.append(path);
        }
    };

    add(selected);
    for (const auto& candidate : JavaUtils().FindJavaPaths()) {
        const QFileInfo file(FS::ResolveExecutable(candidate));
        if (isJavaExecutable(file)) {
            add(file.absoluteFilePath());
        }
    }
    return {{"paths", QJsonArray::fromStringList(paths)}, {"selected", selected}};
}

void saveJavaSelection(const QString& path, const JavaChecker::Result& details)
{
    auto* settings = APPLICATION->settings();
    SettingsObject::Lock lock(settings);
    settings->set("JavaPath", path);
    settings->set("AutomaticJavaSwitch", path.isEmpty());
    settings->set("JavaVersion", details.javaVersion.toString());
    settings->set("JavaArchitecture", details.mojangPlatform);
    settings->set("JavaRealArchitecture", details.realPlatform);
    settings->set("JavaVendor", details.javaVendor);
    settings->reset("JavaSignature");
}

}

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
    auto task = !refresh && QFileInfo(cachedPath).isFile() ? list->loadTask(Net::Mode::Offline) : list->getLoadTask(refresh);
    m_versionTask = task;
    connect(task.get(), &Task::finished, this, [this, list] {
        const auto completed = std::exchange(m_versionTask, Task::Ptr{});
        const auto replies = std::exchange(m_versionReplies, {});
        auto error = completed->wasSuccessful() ? QString{} : completed->failReason();
        if (!completed->wasSuccessful() && error.isEmpty()) {
            error = tr("Prism could not load the Minecraft version catalog.");
        }
        QJsonObject result;
        if (completed->wasSuccessful()) {
            result = versionResult(*list);
            m_lastVersions = result;
        }
        for (const auto& respond : replies) {
            respond(result, error);
        }
    }, Qt::SingleShotConnection);
    if (!task->isRunning()) {
        task->start();
    }
}

void RuntimeCatalog::javaList(Reply reply)
{
    reply(javaResult(), {});
}

void RuntimeCatalog::selectJava(const QString& path, Reply reply)
{
    if (!APPLICATION->isHeadless()) {
        reply({}, tr("Java selection requires the SheepLauncher backend."));
        return;
    }
    if (path.isEmpty()) {
        ++m_javaSelection;
        saveJavaSelection({}, {});
        reply({}, {});
        return;
    }

    const QFileInfo executable(path);
    if (!executable.isAbsolute() || path.contains(QChar::Null) || !isJavaExecutable(executable)) {
        reply({}, tr("Select an executable Java binary using its absolute path."));
        return;
    }
    if (JavaUtils::getJavaCheckPath().isEmpty()) {
        reply({}, tr("The Prism Java checker is missing from this installation."));
        return;
    }

    const auto generation = ++m_javaSelection;
    const auto absolutePath = executable.absoluteFilePath();
    auto* checker = new JavaChecker(absolutePath, {});
    checker->setParent(this);
    connect(checker, &Task::finished, checker, &QObject::deleteLater);
    connect(checker, &JavaChecker::checkFinished, this, [this, generation, absolutePath, reply = std::move(reply)](const JavaChecker::Result& result) {
        if (generation != m_javaSelection) {
            reply({}, tr("A newer Java selection replaced this request."));
            return;
        }
        if (result.validity != JavaChecker::Result::Validity::Valid) {
            reply({}, tr("Prism could not verify the selected Java binary."));
            return;
        }
        saveJavaSelection(absolutePath, result);
        reply({}, {});
    }, Qt::SingleShotConnection);
    checker->start();
}

}

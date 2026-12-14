// SPDX-License-Identifier: GPL-3.0-only

#include "PackCatalog.h"

#include <QFileInfo>
#include <QJsonArray>
#include <QJsonDocument>
#include <QPointer>
#include <QRegularExpression>
#include <algorithm>
#include <limits>
#include <optional>

#include "BuildConfig.h"
#include "InstanceImportTask.h"
#include "ModrinthRequest.h"
#include "modplatform/modrinth/ModrinthAPI.h"

namespace Sheep {
namespace {

bool validId(const QString& id)
{
    static const QRegularExpression s_pattern(QStringLiteral("\\A[A-Za-z0-9_-]{1,64}\\z"));
    return s_pattern.match(id).hasMatch();
}

std::optional<QCryptographicHash::Algorithm> archiveHash(const ModPlatform::IndexedVersion& version)
{
    static const QRegularExpression s_hex(QStringLiteral("\\A[0-9a-fA-F]+\\z"));
    if (!s_hex.match(version.hash).hasMatch()) {
        return std::nullopt;
    }
    if (version.hashType == "sha512" && version.hash.size() == 128) {
        return QCryptographicHash::Sha512;
    }
    if (version.hashType == "sha1" && version.hash.size() == 40) {
        return QCryptographicHash::Sha1;
    }
    return std::nullopt;
}

bool installable(const ModPlatform::IndexedVersion& version, const QString& projectId)
{
    const QUrl url(version.downloadUrl);
    return version.addonId.toString() == projectId && validId(version.fileId.toString()) &&
           QFileInfo(version.fileName).suffix().compare("mrpack", Qt::CaseInsensitive) == 0 && url.isValid() && url.scheme() == "https" &&
           url.host() == BuildConfig.MODRINTH_DOWNLOAD_HOST && url.userInfo().isEmpty() && (url.port() == -1 || url.port() == 443) &&
           archiveHash(version).has_value();
}

void projectVersions(const ModPlatform::IndexedPack& project, const QString& selected, QObject* context, PackReply reply)
{
    const auto projectId = project.addonId.toString();
    const ResourceAPI& api = ModrinthAPI::get();
    const auto url = api.getVersionsURL(
        { .pack = std::make_shared<ModPlatform::IndexedPack>(project), .resourceType = ModPlatform::ResourceType::Modpack });
    if (!url) {
        reply({}, nullptr, QObject::tr("Modrinth did not provide a version catalog."));
        return;
    }

    Net::RPC::Spec<QList<ModPlatform::IndexedVersion>> spec{
        { .url = QUrl(*url) },
        [projectId](const QByteArray& data) -> Result<QList<ModPlatform::IndexedVersion>> {
            const auto document = QJsonDocument::fromJson(data);
            if (!document.isArray()) {
                return std::unexpected(QObject::tr("Modrinth returned an invalid version catalog."));
            }

            QList<ModPlatform::IndexedVersion> versions;
            for (const auto& value : document.array()) {
                const auto item = value.toObject();
                auto version = Modrinth::loadIndexedPackVersion(item);
                if (version && installable(*version, projectId)) {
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
        std::move(spec), context,
        [projectId, projectName = project.name, selected, reply = std::move(reply)](const QList<ModPlatform::IndexedVersion>& versions,
                                                                                    const QString& error) {
            if (!error.isEmpty()) {
                reply({}, nullptr, error);
                return;
            }
            if (!selected.isEmpty()) {
                const auto version = std::ranges::find_if(
                    versions, [&selected](const ModPlatform::IndexedVersion& item) { return item.fileId.toString() == selected; });
                if (version == versions.cend()) {
                    reply({}, nullptr, QObject::tr("That Modrinth modpack version is unavailable."));
                    return;
                }
                QMap<QString, QString> info{ { "pack_id", projectId }, { "pack_version_id", selected } };
                auto* task = new InstanceImportTask(QUrl(version->downloadUrl), false, nullptr, std::move(info));
                task->setExpectedArchiveHash(*archiveHash(*version), version->hash);
                task->setOriginalName(projectName, version->version);
                reply({}, task, {});
                return;
            }

            auto recommended = std::ranges::find_if(versions, [](const ModPlatform::IndexedVersion& item) {
                return item.versionType == ModPlatform::IndexedVersionType::Release;
            });
            if (recommended == versions.cend()) {
                recommended = versions.cbegin();
            }
            QJsonArray items;
            for (auto it = versions.cbegin(); it != versions.cend(); ++it) {
                const auto name = it->version.isEmpty() ? it->versionNumber : it->version;
                items.append(QJsonObject{ { "id", it->fileId.toString() }, { "name", name }, { "recommended", it == recommended } });
            }
            reply({ { "versions", items } }, nullptr, {});
        });
}

}  // namespace

void modrinthCatalog(const QJsonObject& params, QObject* context, PackReply reply)
{
    const auto projectId = params.value("projectId");
    const auto selected = params.value("versionId");
    const ResourceAPI& api = ModrinthAPI::get();
    if (!projectId.isUndefined()) {
        if (!validId(projectId.toString()) || (!selected.isUndefined() && !validId(selected.toString()))) {
            reply({}, nullptr, QObject::tr("Choose a valid Modrinth project and version."));
            return;
        }
        publicModrinthRequest<ModPlatform::IndexedPack>(
            api.getProject(projectId.toString()), context,
            [context = QPointer(context), selected = selected.toString(), reply = std::move(reply)](const ModPlatform::IndexedPack& project,
                                                                                                    const QString& error) mutable {
                if (!error.isEmpty()) {
                    reply({}, nullptr, error);
                    return;
                }
                if (project.resourceType != ModPlatform::ResourceType::Modpack || !validId(project.addonId.toString())) {
                    reply({}, nullptr, QObject::tr("Choose a Modrinth modpack project."));
                    return;
                }
                if (context) {
                    projectVersions(project, selected, context.data(), std::move(reply));
                }
            });
        return;
    }

    const auto offset = params.value("offset");
    const auto query = params.value("query");
    constexpr auto pageSize = ResourceAPI::SearchPageSize;
    constexpr int maxOffset = std::numeric_limits<int>::max() - pageSize;
    const int start = offset.isUndefined() ? 0 : offset.toInt(-1);
    if (!selected.isUndefined() || start < 0 || start > maxOffset ||
        (!query.isUndefined() && (!query.isString() || query.toString().toUtf8().size() > 256))) {
        reply({}, nullptr, QObject::tr("Invalid Modrinth search query or page."));
        return;
    }

    const auto encoded = QString::fromLatin1(QUrl::toPercentEncoding(query.toString().trimmed()));
    publicModrinthRequest<QList<ModPlatform::IndexedPack>>(
        api.searchProjects({ .type = ModPlatform::ResourceType::Modpack, .offset = start, .search = encoded }), context,
        [start, reply = std::move(reply)](const QList<ModPlatform::IndexedPack>& projects, const QString& error) {
            if (!error.isEmpty()) {
                reply({}, nullptr, error);
                return;
            }

            QJsonArray items;
            for (const auto& project : projects) {
                const auto id = project.addonId.toString();
                if (project.resourceType != ModPlatform::ResourceType::Modpack || !validId(id)) {
                    continue;
                }
                items.append(QJsonObject{ { "id", id }, { "name", project.name }, { "description", project.description } });
                if (items.size() == pageSize) {
                    break;
                }
            }
            QJsonObject result{ { "projects", items } };
            const int next = start + pageSize;
            if (projects.size() >= pageSize && next <= maxOffset) {
                result.insert("nextOffset", next);
            }
            reply(result, nullptr, {});
        });
}

}  // namespace Sheep

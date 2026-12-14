// SPDX-License-Identifier: GPL-3.0-only

#include "PackCatalog.h"

#include <QFileInfo>
#include <QJsonArray>
#include <QJsonDocument>
#include <QPointer>
#include <QRegularExpression>
#include <QTextDocumentFragment>
#include <algorithm>
#include <limits>
#include <optional>

#include "BaseInstance.h"
#include "BuildConfig.h"
#include "InstanceImportTask.h"
#include "ModrinthRequest.h"
#include "modplatform/modrinth/ModrinthAPI.h"
#include "ui/widgets/ModFilterWidget.h"

namespace Sheep {
namespace {

bool validId(const QString& id)
{
    static const QRegularExpression s_pattern(QStringLiteral("\\A[A-Za-z0-9_-]{1,64}\\z"));
    return s_pattern.match(id).hasMatch();
}

std::optional<ModFilterWidget::Filter> packFilters(const QJsonObject& params)
{
    ModFilterWidget::Filter filter{};
    const auto options = params.value("filters").toObject();
    const auto game = options.value("gameVersion").toString().trimmed();
    const auto loader = options.value("loader").toString().trimmed().toLower();
    const auto category = options.value("category").toString().trimmed().toLower();
    static const QRegularExpression s_versionPattern(QStringLiteral("\\A[A-Za-z0-9][A-Za-z0-9_. -]{0,63}\\z"));
    static const QRegularExpression s_categoryPattern(QStringLiteral("\\A[a-z0-9][a-z0-9_ -]{0,63}\\z"));
    if (!game.isEmpty()) {
        if (!s_versionPattern.match(game).hasMatch()) {
            return std::nullopt;
        }
        filter.versions.emplace_back(game);
    }
    if (!loader.isEmpty()) {
        const auto type = ModLoaderType::fromString(loader);
        if (type == ModLoaderType::DataPack || !ModrinthAPI::get().supportsModLoader(type)) {
            return std::nullopt;
        }
        filter.loaders.insert(type);
    }
    if (!category.isEmpty()) {
        if (!s_categoryPattern.match(category).hasMatch()) {
            return std::nullopt;
        }
        filter.categoryIds.append(category);
    }
    return filter;
}

QJsonObject packDetails(const ModPlatform::IndexedPack& project)
{
    const auto& extra = project.extraData;
    const auto projectUrl = QString("https://modrinth.com/modpack/%1").arg(project.addonId.toString());
    QJsonObject links{
        { "project", projectUrl },     { "wiki", extra.wikiUrl },       { "source", extra.sourceUrl },
        { "issues", extra.issuesUrl }, { "discord", extra.discordUrl },
    };
    auto description = project.description;
    if (extra.status == "archived") {
        description.prepend(QObject::tr("This project has been archived.") + "\n\n");
    }
    if (!extra.body.isEmpty()) {
        description += "\n\n" + QTextDocumentFragment::fromMarkdown(extra.body, QTextDocument::MarkdownNoHTML).toPlainText();
    }
    return { { "description", description.trimmed() }, { "links", links } };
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

using VersionReply = std::function<void(const QList<ModPlatform::IndexedVersion>&, const QString&)>;

void loadVersions(const ModPlatform::IndexedPack& project, bool changelogs, QObject* context, VersionReply callback)
{
    const auto projectId = project.addonId.toString();
    const ResourceAPI& api = ModrinthAPI::get();
    const auto url = api.getVersionsURL({
        .pack = std::make_shared<ModPlatform::IndexedPack>(project),
        .resourceType = ModPlatform::ResourceType::Modpack,
        .includeChangelog = changelogs,
    });
    if (!url) {
        callback({}, QObject::tr("Modrinth did not provide a version catalog."));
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
                auto item = value.toObject();
                if (item.value("changelog").isNull()) {
                    item.remove("changelog");
                }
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
    publicModrinthRequest<QList<ModPlatform::IndexedVersion>>(std::move(spec), context, std::move(callback));
}

void projectVersions(const ModPlatform::IndexedPack& project,
                     const QString& selected,
                     ModFilterWidget::Filter filter,
                     QObject* context,
                     PackReply reply)
{
    const auto projectId = project.addonId.toString();
    loadVersions(
        project, false, context,
        [projectId, projectName = project.name, selected, filter = std::move(filter),
         details = selected.isEmpty() ? packDetails(project) : QJsonObject{},
         reply = std::move(reply)](QList<ModPlatform::IndexedVersion> versions, const QString& error) mutable {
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

            versions.removeIf([&filter](const ModPlatform::IndexedVersion& item) { return !filter.checkModpackFilters(item); });
            auto recommended = std::ranges::find_if(versions, [](const ModPlatform::IndexedVersion& item) {
                return item.versionType == ModPlatform::IndexedVersionType::Release;
            });
            if (recommended == versions.cend()) {
                recommended = versions.begin();
            }
            QJsonArray items;
            for (auto it = versions.cbegin(); it != versions.cend(); ++it) {
                const auto name = it->getVersionDisplayString();
                items.append(QJsonObject{ { "id", it->fileId.toString() }, { "name", name }, { "recommended", it == recommended } });
            }
            details.insert("versions", items);
            reply(details, nullptr, {});
        });
}

}  // namespace

void modrinthUpdates(const BaseInstance& instance, const QJsonObject& params, bool apply, QObject* context, PackReply reply)
{
    const auto installedProject = instance.getManagedPackID();
    const auto installedVersion = instance.getManagedPackVersionID();
    const auto installedName = instance.getManagedPackVersionName();
    const auto localName = installedProject.isEmpty() ? instance.getManagedPackName().trimmed() : QString{};
    auto projectId = installedProject;
    const auto selected = params.value("versionId").toString();
    QUrl source;
    if (params.contains("url")) {
        source = QUrl(params.value("url").toString(), QUrl::StrictMode);
        const auto parts = source.path().split('/');
        if (!source.isValid() || source.scheme() != "https" || source.host() != BuildConfig.MODRINTH_DOWNLOAD_HOST ||
            !source.userInfo().isEmpty() || source.hasQuery() || source.hasFragment() || source.port() != -1 || parts.size() != 6 ||
            parts[1] != "data" || parts[3] != "versions" || !validId(parts[2]) || !validId(parts[4]) ||
            !parts[5].endsWith(".mrpack", Qt::CaseInsensitive)) {
            reply({}, nullptr, QObject::tr("Enter a direct HTTPS download link from Modrinth for a .mrpack file."));
            return;
        }
        if (!installedProject.isEmpty() && installedProject != parts[2]) {
            reply({}, nullptr, QObject::tr("This download belongs to a different Modrinth project."));
            return;
        }
        projectId = parts[2];
    }
    if (!validId(projectId) || (installedProject.isEmpty() && localName.isEmpty())) {
        reply({}, nullptr, QObject::tr("This pack has no Modrinth project. Choose a local archive or a Modrinth link."));
        return;
    }
    const QJsonObject installed{ { "project", installedProject }, { "id", installedVersion }, { "name", installedName } };
    if (apply && (!validId(selected) || params.value("installed").toObject() != installed)) {
        reply({}, nullptr, QObject::tr("The installed version changed. Reload the modpack versions."));
        return;
    }

    const ModPlatform::IndexedPack project{ .addonId = projectId };
    loadVersions(project, !apply, context,
                 [projectId, installed, source, localName, instanceId = instance.id(), selected, apply,
                  expectedHash = params.value("hash").toString(),
                  reply = std::move(reply)](const QList<ModPlatform::IndexedVersion>& versions, const QString& error) {
                     if (!error.isEmpty()) {
                         reply({}, nullptr, error);
                         return;
                     }

                     QJsonArray choices;
                     for (const auto& version : versions) {
                         if (!source.isEmpty() && QUrl(version.downloadUrl) != source) {
                             continue;
                         }
                         const auto id = version.fileId.toString();
                         const auto current =
                             installed.value("id").toString().isEmpty()
                                 ? installed.value("name") == version.versionNumber || installed.value("name") == version.version
                                 : installed.value("id") == id;
                         if (!apply) {
                             choices.append(QJsonObject{
                                 { "id", id },
                                 { "name", version.getVersionDisplayString() },
                                 { "current", current },
                                 { "hash", version.hash },
                                 { "changelog", version.changelog },
                             });
                             continue;
                         }
                         if (id != selected) {
                             continue;
                         }
                         if (current) {
                             reply({}, nullptr, QObject::tr("This version is already installed."));
                             return;
                         }
                         if (expectedHash != version.hash) {
                             reply({}, nullptr, QObject::tr("The archive changed. Reload the modpack versions."));
                             return;
                         }
                         QMap<QString, QString> info{
                             { "pack_id", projectId },
                             { "pack_version_id", id },
                             { "original_instance_id", instanceId },
                             { "expected_pack_name", localName },
                         };
                         auto* task = new InstanceImportTask(QUrl(version.downloadUrl), false, nullptr, std::move(info));
                         task->setExpectedArchiveHash(*archiveHash(version), version.hash);
                         reply({}, task, {});
                         return;
                     }
                     if (choices.isEmpty()) {
                         reply({}, nullptr, QObject::tr("No matching Modrinth pack version is available."));
                         return;
                     }
                     reply({ { "versions", choices }, { "installed", installed } }, nullptr, {});
                 });
}

void modrinthCatalog(const QJsonObject& params, QObject* context, PackReply reply)
{
    auto filter = packFilters(params);
    if (!filter) {
        reply({}, nullptr, QObject::tr("Enter a valid Minecraft version, mod loader and Modrinth category."));
        return;
    }
    const auto projectId = params.value("projectId");
    const auto selected = params.value("versionId");
    const ResourceAPI& api = ModrinthAPI::get();
    const auto query = params.value("query");
    const auto term = query.toString().trimmed();
    const bool lookup = projectId.isUndefined() && term.startsWith('#');
    if (!projectId.isUndefined() || lookup) {
        const auto id = lookup ? term.mid(1).trimmed() : projectId.toString();
        if (!validId(id) || (lookup && !selected.isUndefined()) || (!selected.isUndefined() && !validId(selected.toString()))) {
            reply({}, nullptr, QObject::tr("Choose a valid Modrinth project and version."));
            return;
        }
        publicModrinthRequest<ModPlatform::IndexedPack>(
            api.getProject(id), context,
            [context = QPointer(context), lookup, filter = *filter, selected = selected.toString(), reply = std::move(reply)](
                const ModPlatform::IndexedPack& project, const QString& error) mutable {
                if (!error.isEmpty()) {
                    reply({}, nullptr, error);
                    return;
                }
                if (project.resourceType != ModPlatform::ResourceType::Modpack || !validId(project.addonId.toString())) {
                    reply({}, nullptr, QObject::tr("Choose a Modrinth modpack project."));
                    return;
                }
                if (lookup) {
                    const QJsonObject item{
                        { "id", project.addonId.toString() },
                        { "name", project.name },
                        { "description", project.description },
                    };
                    reply({ { "projects", QJsonArray{ item } } }, nullptr, {});
                    return;
                }
                if (context) {
                    projectVersions(project, selected, std::move(filter), context.data(), std::move(reply));
                }
            });
        return;
    }

    const auto offset = params.value("offset");
    constexpr auto pageSize = ResourceAPI::SearchPageSize;
    constexpr int maxOffset = std::numeric_limits<int>::max() - pageSize;
    const int start = offset.isUndefined() ? 0 : offset.toInt(-1);
    if (!selected.isUndefined() || start < 0 || start > maxOffset ||
        (!query.isUndefined() && (!query.isString() || query.toString().toUtf8().size() > 256))) {
        reply({}, nullptr, QObject::tr("Invalid Modrinth search query or page."));
        return;
    }

    const auto sorting = api.getSortingMethods();
    const auto sort = std::ranges::find(sorting, params.value("sort").toString("relevance"), &ResourceAPI::SortingMethod::name);
    if (sort == sorting.end()) {
        reply({}, nullptr, QObject::tr("Choose a supported Modrinth sort."));
        return;
    }
    const ResourceAPI::SearchArgs args{
        .type = ModPlatform::ResourceType::Modpack,
        .offset = start,
        .search = QString::fromLatin1(QUrl::toPercentEncoding(term)),
        .sorting = *sort,
        .loaders = filter->loaders,
        .versions = filter->versions,
        .categoryIds = filter->categoryIds,
    };
    publicModrinthRequest<QList<ModPlatform::IndexedPack>>(
        api.searchProjects(args), context,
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

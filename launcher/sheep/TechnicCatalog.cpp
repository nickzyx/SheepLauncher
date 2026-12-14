// SPDX-License-Identifier: GPL-3.0-only

#include "PackCatalog.h"

#include <QJsonArray>
#include <QRegularExpression>
#include <QSet>
#include <QUrlQuery>

#include <algorithm>

#include "Application.h"
#include "BuildConfig.h"
#include "Json.h"
#include "modplatform/technic/SingleZipPackInstallTask.h"
#include "modplatform/technic/SolderPackInstallTask.h"
#include "modplatform/technic/SolderPackManifest.h"
#include "net/ApiRequest.h"
#include "settings/SettingsObject.h"

namespace Sheep {
namespace {

bool validSlug(const QString& slug)
{
    static const QRegularExpression s_slugPattern(R"(\A[A-Za-z0-9_-]{1,128}\z)");
    return slug != "vanilla" && s_slugPattern.match(slug).hasMatch();
}

bool validVersion(const QString& version)
{
    static const QRegularExpression s_versionPattern(R"(\A[^/\\%\p{Cc}]{1,128}\z)");
    return version != "." && version != ".." && !version.trimmed().isEmpty() && s_versionPattern.match(version).hasMatch();
}

QUrl technicUrl(const QString& path, const QString& search = {})
{
    auto url = QUrl(BuildConfig.TECHNIC_API_BASE_URL).resolved(QUrl(path));
    QUrlQuery query;
    query.addQueryItem("build", BuildConfig.TECHNIC_API_BUILD);
    // QUrlQuery treats '+' as a literal, but search servers may decode it as a space.
    if (!search.isEmpty()) {
        query.addQueryItem("q", QString::fromLatin1(QUrl::toPercentEncoding(search)));
    }
    if (path == "search" || path == "trending") {
        const auto clientId = APPLICATION->settings()->get("TechnicClientID").toString();
        if (!clientId.isEmpty()) {
            query.addQueryItem("cid", QString::fromLatin1(QUrl::toPercentEncoding(clientId)));
        }
    }
    url.setQuery(query);
    return url;
}

using JsonReply = std::function<void(Result<QJsonObject>)>;

void fetchTechnic(const QUrl& url, QObject* context, const JsonReply& reply)
{
    auto* job = new NetJob("Technic catalog", APPLICATION->network());
    job->setParent(context);
    job->setAskRetry(false);
    auto [action, response] = Net::ApiRequest::makeByteArray(url);
    job->addNetAction(action);
    QObject::connect(job, &NetJob::succeeded, job, [job, response, reply] {
        job->deleteLater();
        reply(Json::requireObject(*response));
    });
    QObject::connect(job, &NetJob::failed, job, [job, reply](const QString& reason) {
        job->deleteLater();
        reply(std::unexpected(reason));
    });
    job->start();
}

bool validDownload(const QUrl& url)
{
    return url.isValid() && !url.host().isEmpty() && url.userInfo().isEmpty() && (url.scheme() == "https" || url.scheme() == "http");
}

struct TechnicPack {
    QString name;
    QString slug;
    QString minecraftVersion;
    QString currentVersion;
    QString description;
    QString website;
    QUrl download;
    bool solder;
};

void replyWithVersions(const TechnicPack& pack,
                       const QList<QString>& versions,
                       const QString& recommended,
                       const QString& versionId,
                       const PackReply& reply)
{
    if (versions.isEmpty()) {
        reply({}, nullptr, QObject::tr("This Technic pack has no installable versions."));
        return;
    }

    if (!versionId.isEmpty()) {
        if (!versions.contains(versionId)) {
            reply({}, nullptr, QObject::tr("Unknown Technic pack version."));
            return;
        }
        InstanceTask* task = nullptr;
        if (pack.solder) {
            task = new Technic::SolderPackInstallTask(APPLICATION->network(), pack.download, pack.slug, versionId, pack.minecraftVersion);
        } else {
            task = new Technic::SingleZipPackInstallTask(pack.download, pack.minecraftVersion);
        }
        task->setOriginalName(pack.name, versionId);
        reply({}, task, {});
        return;
    }

    QJsonArray result;
    const auto preferred = versions.contains(recommended) ? recommended : versions.constFirst();
    for (const auto& version : versions) {
        result.append(QJsonObject{ { "id", version }, { "name", version }, { "recommended", version == preferred } });
    }
    reply({ { "versions", result }, { "description", pack.description }, { "links", QJsonObject{ { "project", pack.website } } } }, nullptr,
          {});
}

void readTechnicPack(const QJsonObject& object, const QString& slug, const QString& versionId, QObject* context, const PackReply& reply)
{
    TechnicPack pack{
        .name = object.value("displayName").toString(),
        .slug = slug,
        .minecraftVersion = object.value("minecraft").toString(),
        .currentVersion = object.value("version").toString(),
        .description = object.value("description").toString(),
        .website = object.value("platformUrl").toString(),
        .download = QUrl(object.value("url").toString()),
        .solder = false,
    };
    if (object.contains("error") || object.value("name").toString() != slug || pack.name.isEmpty()) {
        reply({}, nullptr, QObject::tr("Unknown Technic pack."));
        return;
    }

    if (pack.download.isEmpty()) {
        pack.solder = true;
        pack.download = QUrl(object.value("solder").toString());
    }
    if (!validDownload(pack.download)) {
        reply({}, nullptr, QObject::tr("Technic returned an invalid download for this pack."));
        return;
    }

    if (!pack.solder) {
        const auto versions = validVersion(pack.currentVersion) ? QList<QString>{ pack.currentVersion } : QList<QString>{};
        replyWithVersions(pack, versions, pack.currentVersion, versionId, reply);
        return;
    }

    pack.download = pack.download.adjusted(QUrl::StripTrailingSlash);
    auto solderUrl = pack.download;
    solderUrl.setPath(pack.download.path(QUrl::FullyEncoded) + "/modpack/" + slug, QUrl::StrictMode);
    solderUrl.setFragment({});
    fetchTechnic(solderUrl, context, [pack, versionId, reply](Result<QJsonObject> response) {
        if (!response) {
            reply({}, nullptr, QObject::tr("Could not load Technic Solder versions. %1").arg(response.error()));
            return;
        }
        TechnicSolder::Pack details;
        if (const auto loaded = TechnicSolder::loadPack(details, *response); !loaded) {
            reply({}, nullptr, QObject::tr("Technic Solder returned invalid pack versions."));
            return;
        }

        std::ranges::reverse(details.builds);
        QList<QString> versions;
        QSet<QString> seen;
        for (const auto& build : details.builds) {
            if (validVersion(build) && !seen.contains(build)) {
                versions.append(build);
                seen.insert(build);
            }
        }
        replyWithVersions(pack, versions, details.recommended, versionId, reply);
    });
}

void readTechnicSearch(const QString& query, int offset, QObject* context, const PackReply& reply)
{
    if (query.startsWith('#')) {
        const auto slug = query.mid(1);
        if (!validSlug(slug)) {
            reply({}, nullptr, QObject::tr("Invalid Technic pack ID."));
            return;
        }
        if (offset > 0) {
            reply({ { "projects", QJsonArray{} } }, nullptr, {});
            return;
        }
        fetchTechnic(technicUrl("modpack/" + slug), context, [slug, reply](Result<QJsonObject> response) {
            if (!response) {
                reply({}, nullptr, QObject::tr("Could not load the Technic pack. %1").arg(response.error()));
                return;
            }
            QJsonArray projects;
            const auto name = response->value("displayName").toString();
            if (!response->contains("error") && response->value("name").toString() == slug && !name.isEmpty()) {
                projects.append(QJsonObject{
                    { "id", slug },
                    { "name", name },
                    { "description", response->value("description").toString() },
                    { "logoUrl", response->value("icon").toObject().value("url").toString() },
                });
            }
            reply({ { "projects", projects } }, nullptr, {});
        });
        return;
    }

    fetchTechnic(technicUrl(query.isEmpty() ? "trending" : "search", query), context, [offset, reply](Result<QJsonObject> response) {
        if (!response) {
            reply({}, nullptr, QObject::tr("Could not load the Technic catalog. %1").arg(response.error()));
            return;
        }
        auto packs = Json::requireArray(*response, "modpacks");
        if (!packs) {
            reply({}, nullptr, QObject::tr("Technic returned an invalid catalog."));
            return;
        }

        // Technic returns a single ranked list.
        QJsonArray projects;
        QSet<QString> seen;
        for (const auto& value : *packs) {
            const auto pack = value.toObject();
            const auto slug = pack.value("slug").toString();
            const auto name = pack.value("name").toString();
            if (validSlug(slug) && !name.isEmpty() && !seen.contains(slug)) {
                seen.insert(slug);
                if (seen.size() > offset) {
                    projects.append(QJsonObject{
                        { "id", slug },
                        { "name", name },
                        { "description", pack.value("description").toString() },
                        { "logoUrl", pack.value("iconUrl").toString() },
                    });
                }
            }
        }
        reply({ { "projects", projects } }, nullptr, {});
    });
}

}  // namespace

void technicCatalog(const QJsonObject& params, QObject* context, const PackReply& reply)
{
    const auto query = params.value("query").toString().trimmed();
    const auto offset = params.contains("offset") ? params.value("offset").toInt(-1) : 0;
    const auto slug = params.value("projectId").toString();
    const auto versionId = params.value("versionId").toString();
    if (offset < 0 || query.size() > 512 || (params.contains("query") && !params.value("query").isString()) ||
        (params.contains("projectId") && !validSlug(slug)) ||
        (params.contains("versionId") && (slug.isEmpty() || !validVersion(versionId)))) {
        reply({}, nullptr, QObject::tr("Invalid Technic catalog request."));
        return;
    }

    if (slug.isEmpty()) {
        readTechnicSearch(query, offset, context, reply);
        return;
    }

    fetchTechnic(technicUrl("modpack/" + slug), context, [slug, versionId, context, reply](Result<QJsonObject> response) {
        if (!response) {
            reply({}, nullptr, QObject::tr("Could not load the Technic pack. %1").arg(response.error()));
            return;
        }
        readTechnicPack(*response, slug, versionId, context, reply);
    });
}

}  // namespace Sheep

// SPDX-License-Identifier: GPL-3.0-only

#include "PackCatalog.h"
#include "PackCatalogModel.h"

#include <QElapsedTimer>
#include <QJsonArray>
#include <QSet>
#include <QTextDocumentFragment>
#include <algorithm>
#include <limits>
#include <utility>

#include "Application.h"
#include "BuildConfig.h"
#include "Json.h"
#include "modplatform/ftb/FTBPackInstallTask.h"
#include "ui/pages/modplatform/ftb/FtbFilterModel.h"

namespace Sheep {
namespace {

constexpr int g_pageSize = 20;
constexpr int g_metadataBatchSize = 8;
constexpr int g_catalogLifetimeMs = 10 * 60 * 1000;

int packId(const QJsonValue& value)
{
    bool ok = false;
    const auto text = value.toString();
    const int id = text.toInt(&ok);
    return ok && id > 0 && text == QString::number(id) ? id : 0;
}

QUrl packUrl(int id)
{
    return { BuildConfig.FTB_API_BASE_URL + QString("/modpack/%1").arg(id) };
}

NetJob::Ptr catalogJob(int concurrency = 1)
{
    auto job = makeShared<NetJob>(QObject::tr("FTB catalog"), APPLICATION->network(), concurrency);
    job->setAskRetry(false);
    return job;
}

Result<FTB::Modpack> readPack(const QByteArray& response, int expectedId)
{
    return Json::requireObject(response, "FTB modpack").and_then([expectedId](const QJsonObject& object) -> Result<FTB::Modpack> {
        FTB::Modpack pack{};
        TRY(FTB::loadModpack(pack, object))
        if (pack.id != expectedId) {
            return std::unexpected(QObject::tr("FTB returned an unexpected project ID."));
        }
        return pack;
    });
}

void replyWithPack(const FTB::Modpack& pack, int versionId, const PackReply& reply)
{
    QSet<int> seen;
    QJsonArray versions;
    // Prism displays versions in reverse API order and selects the first.
    for (auto it = pack.versions.crbegin(); it != pack.versions.crend(); ++it) {
        if (it->id <= 0 || it->name.isEmpty() || seen.contains(it->id)) {
            continue;
        }

        if (versionId == it->id) {
            auto* task = new FTB::PackInstallTask(pack, *it);
            reply({}, task, {});
            return;
        }
        seen.insert(it->id);
        versions.append(QJsonObject{ { "id", QString::number(it->id) }, { "name", it->name }, { "recommended", versions.isEmpty() } });
    }

    if (versionId != 0) {
        reply({}, nullptr, QObject::tr("The selected FTB version is unavailable."));
        return;
    }
    reply(
        {
            { "versions", versions },
            { "description", QTextDocumentFragment::fromMarkdown(pack.description, QTextDocument::MarkdownNoHTML).toPlainText() },
        },
        nullptr, {});
}

class FtbCatalog final : public QObject {
   public:
    using QObject::QObject;

    void search(QString query, std::optional<Ftb::FilterModel::Sorting> sort, int offset, PackReply reply)
    {
        if (m_age.isValid() && m_age.hasExpired(g_catalogLifetimeMs) && !m_job) {
            m_age.invalidate();
            m_index.clear();
            m_packs.clear();
            m_nextPack = 0;
            m_metadataError.clear();
        }
        m_searches.append({ .query = std::move(query), .sort = sort, .offset = offset, .reply = std::move(reply) });
        if (!m_job) {
            advance();
        }
    }

    void project(int id, int versionId, PackReply reply)
    {
        if (m_age.isValid() && !m_age.hasExpired(g_catalogLifetimeMs)) {
            for (const auto& pack : std::as_const(m_packs)) {
                if (pack.id == id) {
                    replyWithPack(pack, versionId, reply);
                    return;
                }
            }
        }

        const auto job = catalogJob();
        auto [action, response] = Net::Request::makeByteArray(packUrl(id));
        job->addNetAction(action);
        connect(
            job.get(), &Task::finished, this,
            [job, response, id, versionId, reply = std::move(reply)] {
                if (!job->wasSuccessful()) {
                    reply({}, nullptr, job->failReason());
                    return;
                }
                auto pack = readPack(*response, id);
                if (!pack) {
                    reply({}, nullptr, pack.error());
                    return;
                }
                replyWithPack(*pack, versionId, reply);
            },
            Qt::SingleShotConnection);
        job->start();
    }

   private:
    struct Search {
        QString query;
        std::optional<Ftb::FilterModel::Sorting> sort;
        int offset;
        PackReply reply;
    };

    struct PackRequest {
        int id;
        Net::Request::Ptr action;
        QByteArray* response;
    };

    void advance()
    {
        if (!m_age.isValid()) {
            requestIndex();
            return;
        }

        const bool exhausted = m_nextPack == m_index.size();
        if (exhausted && m_packs.isEmpty() && !m_metadataError.isEmpty()) {
            failSearches(m_metadataError);
            return;
        }

        for (auto& request : std::exchange(m_searches, {})) {
            // Sorted pages require the complete index. Preserve fast incremental paging in catalog order.
            if (request.sort && !exhausted) {
                m_searches.append(std::move(request));
                continue;
            }
            auto result = PackCatalogModel(m_packs).page<Ftb::FilterModel>(request.query, request.sort, request.offset, g_pageSize);
            if (!result.contains("nextOffset") && !exhausted) {
                m_searches.append(std::move(request));
                continue;
            }
            QMetaObject::invokeMethod(
                this, [reply = std::move(request.reply), result = std::move(result)] { reply(result, nullptr, {}); }, Qt::QueuedConnection);
        }

        if (!m_searches.isEmpty()) {
            requestPacks();
        }
    }

    void failSearches(const QString& error)
    {
        const auto searches = std::exchange(m_searches, {});
        for (const auto& search : searches) {
            search.reply({}, nullptr, error);
        }
    }

    void requestIndex()
    {
        m_job = catalogJob();
        auto [action, response] = Net::Request::makeByteArray(QUrl(BuildConfig.FTB_API_BASE_URL + "/modpack/all"));
        m_job->addNetAction(action);
        connect(m_job.get(), &Task::finished, this, [this, response] {
            const auto job = std::exchange(m_job, NetJob::Ptr{});
            if (!job->wasSuccessful()) {
                failSearches(job->failReason());
                return;
            }
            auto ids = Json::requireObject(*response, "FTB catalog").and_then([](const QJsonObject& object) {
                return Json::requireArray(object, "packs");
            });
            if (!ids) {
                failSearches(ids.error());
                return;
            }

            QList<int> index;
            QSet<int> seen;
            for (const auto& value : *ids) {
                const auto id = value.toInt();
                if (id <= 0) {
                    failSearches(tr("The FTB catalog contains an invalid project ID."));
                    return;
                }
                if (!seen.contains(id)) {
                    index.append(id);
                    seen.insert(id);
                }
            }
            m_index = std::move(index);
            m_age.start();
            advance();
        });
        m_job->start();
    }

    void requestPacks()
    {
        m_job = catalogJob(4);
        QList<PackRequest> requests;
        const auto end = std::min(m_nextPack + g_metadataBatchSize, m_index.size());
        for (auto i = m_nextPack; i < end; ++i) {
            const int id = m_index.at(i);
            auto [action, response] = Net::Request::makeByteArray(packUrl(id));
            m_job->addNetAction(action);
            requests.append({ .id = id, .action = action, .response = response });
        }
        connect(m_job.get(), &Task::finished, this, [this, requests = std::move(requests), end] {
            const auto job = std::exchange(m_job, NetJob::Ptr{});
            for (const auto& request : requests) {
                if (!request.action->wasSuccessful() && request.action->replyStatusCode() != 404) {
                    failSearches(request.action->failReason());
                    return;
                }
            }
            for (const auto& request : requests) {
                if (!request.action->wasSuccessful()) {
                    continue;
                }
                auto pack = readPack(*request.response, request.id);
                if (!pack) {
                    m_metadataError = pack.error();
                    qWarning() << "Could not load FTB project" << request.id << m_metadataError;
                    continue;
                }
                if (!pack->versions.isEmpty()) {
                    m_packs.append(std::move(*pack));
                }
            }
            m_nextPack = end;
            advance();
        });
        m_job->start();
    }

    QElapsedTimer m_age;
    NetJob::Ptr m_job;
    QList<Search> m_searches;
    QList<int> m_index;
    QList<FTB::Modpack> m_packs;
    qsizetype m_nextPack = 0;
    QString m_metadataError;
};

}  // namespace

void ftbCatalog(const QJsonObject& params, QObject* context, PackReply reply)
{
    const auto project = params.value("projectId");
    const auto version = params.value("versionId");
    const auto id = packId(project);
    const auto versionId = packId(version);
    if ((!project.isUndefined() && id == 0) || (!version.isUndefined() && (id == 0 || versionId == 0))) {
        reply({}, nullptr, QObject::tr("Invalid FTB project or version ID."));
        return;
    }

    auto* service = static_cast<FtbCatalog*>(context->findChild<QObject*>("ftbCatalog", Qt::FindDirectChildrenOnly));
    if (!service) {
        service = new FtbCatalog(context);
        service->setObjectName("ftbCatalog");
    }

    if (id != 0) {
        service->project(id, versionId, std::move(reply));
        return;
    }

    const auto offsetValue = params.value("offset");
    const auto offset = offsetValue.isUndefined() ? 0 : offsetValue.toInt(-1);
    if (offset < 0 || offset > std::numeric_limits<int>::max() - g_pageSize) {
        reply({}, nullptr, QObject::tr("Invalid FTB catalog offset."));
        return;
    }
    const auto sorting = params.value("sort").toString("catalog");
    std::optional<Ftb::FilterModel::Sorting> sort;
    if (sorting == "plays") {
        sort = Ftb::FilterModel::ByPlays;
    } else if (sorting == "installs") {
        sort = Ftb::FilterModel::ByInstalls;
    } else if (sorting == "name") {
        sort = Ftb::FilterModel::ByName;
    } else if (sorting != "catalog") {
        reply({}, nullptr, QObject::tr("Choose a supported FTB sort."));
        return;
    }
    service->search(params.value("query").toString().trimmed(), sort, offset, std::move(reply));
}

}  // namespace Sheep

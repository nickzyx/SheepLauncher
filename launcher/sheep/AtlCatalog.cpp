// SPDX-License-Identifier: GPL-3.0-only

#include "PackCatalog.h"
#include "PackCatalogModel.h"
#include "PackPrompts.h"

#include <QJsonArray>
#include <QJsonDocument>
#include <QPointer>
#include <QRegularExpression>
#include <QSet>
#include <QTextDocumentFragment>

#include <algorithm>
#include <utility>

#include "Application.h"
#include "BuildConfig.h"
#include "modplatform/atlauncher/ATLPackIndex.h"
#include "modplatform/atlauncher/ATLPackInstallTask.h"
#include "net/ApiRequest.h"
#include "ui/pages/modplatform/atlauncher/AtlFilterModel.h"
#include "ui/pages/modplatform/atlauncher/AtlOptionalModDialog.h"

namespace Sheep {
namespace {

class AtlInstallDefaults : public ATLauncher::UserInteractionSupport {
   public:
    std::optional<QList<QString>> chooseOptionalMods(const ATLauncher::PackVersion& /*version*/,
                                                     QList<ATLauncher::VersionMod> mods) override
    {
        QHash<QString, QStringList> dependencies;
        QSet<QString> selected;
        QList<QString> pending;
        for (const auto& mod : mods) {
            if (!mod.client) {
                continue;
            }
            dependencies.insert(mod.name, mod.depends);
            if (mod.selected) {
                pending.append(mod.name);
            }
        }
        while (!pending.isEmpty()) {
            const auto name = pending.takeLast();
            if (!dependencies.contains(name) || selected.contains(name)) {
                continue;
            }
            selected.insert(name);
            pending.append(dependencies.value(name));
        }
        return selected.values();
    }

    QString chooseVersion(Meta::VersionList::Ptr versions, QString minecraftVersion) override
    {
        QString fallback;
        for (const auto& version : versions->versions()) {
            const auto requirements = version->requiredSet();
            if (!minecraftVersion.isEmpty() && std::ranges::none_of(requirements, [&minecraftVersion](const auto& requirement) {
                    return requirement.uid == "net.minecraft" && requirement.equalsVersion == minecraftVersion;
                })) {
                continue;
            }
            if (version->isRecommended()) {
                return version->descriptor();
            }
            if (fallback.isEmpty()) {
                fallback = version->descriptor();
            }
        }
        return fallback;
    }

    void displayMessage(QString message) override { qInfo() << "ATLauncher install message:" << message; }
};

class AtlOptionalModsPrompt final : public QObject {
   public:
    AtlOptionalModsPrompt(ATLauncher::PackInstallTask& task,
                          PackPrompts& prompts,
                          const ATLauncher::PackVersion& version,
                          QList<ATLauncher::VersionMod> mods)
        : QObject(&task), m_task(task), m_prompts(&prompts), m_model(nullptr, version, std::move(mods))
    {
        connect(&m_model, &AtlOptionalModListModel::shareCodeFinished, this, [this](const QString& error) { update(error); });
        connect(&task, &Task::finished, this, [this] {
            dismiss();
            deleteLater();
        });
        m_id = prompts.show(state(), [self = QPointer(this)](const QJsonObject& response) {
            return self ? self->respond(response) : tr("This ATLauncher decision is no longer pending.");
        });
    }

    ~AtlOptionalModsPrompt() override { dismiss(); }

   private:
    QJsonObject state(const QString& error = {}) const
    {
        QJsonArray items;
        for (int row = 0; row < m_model.rowCount({}); ++row) {
            using Model = AtlOptionalModListModel;
            const auto name = m_model.data(m_model.index(row, Model::NameColumn), Qt::DisplayRole).toString();
            const auto description = m_model.data(m_model.index(row, Model::DescriptionColumn), Qt::DisplayRole).toString();
            const auto warning = m_model.warningAt(row);
            const auto selected = m_model.data(m_model.index(row, Model::EnabledColumn), Qt::CheckStateRole).toInt() == Qt::Checked;
            QJsonObject item{ { "name", name }, { "selected", selected } };
            if (!description.isEmpty()) {
                item.insert("description", description);
            }
            if (!warning.isEmpty()) {
                const auto plain = QTextDocumentFragment::fromHtml(warning).toPlainText().trimmed();
                item.insert("warning", plain.isEmpty() ? tr("This mod has an ATLauncher warning.") : plain);
            }
            items.append(item);
        }
        QJsonObject result{ { "kind", "atlauncher" }, { "items", items }, { "busy", m_model.shareCodePending() } };
        if (!error.isEmpty()) {
            result.insert("error", error);
        }
        return result;
    }

    void update(const QString& error = {})
    {
        if (m_prompts && !m_id.isEmpty()) {
            m_prompts->update(m_id, state(error));
        }
    }

    void dismiss()
    {
        m_model.cancelShareCode();
        if (m_prompts && !m_id.isEmpty()) {
            m_prompts->close(m_id);
        }
        m_id.clear();
    }

    QString respond(const QJsonObject& response)
    {
        const auto action = response.value("action").toString();
        if (action == "cancel") {
            dismiss();
            m_task.continueWithOptionalMods(std::nullopt);
            return {};
        }
        if (m_model.shareCodePending()) {
            return tr("Wait for ATLauncher to check the share code.");
        }
        if (action == "accept") {
            dismiss();
            m_task.continueWithOptionalMods(m_model.getResult());
            return {};
        }
        if (action == "toggle") {
            const auto row = response.value("index").toInt(-1);
            if (row < 0 || row >= m_model.rowCount({})) {
                return tr("Invalid ATLauncher optional mod selection.");
            }
            if (!m_model.toggleMod(row, response.value("confirmed").toBool())) {
                return tr("Review the warning before enabling this mod.");
            }
        } else if (action == "none") {
            m_model.clearAll();
        } else if (action == "recommended") {
            m_model.selectRecommended();
        } else if (action == "share") {
            if (const auto error = m_model.useShareCode(response.value("code").toString()); !error.isEmpty()) {
                update(error);
                return {};
            }
        } else {
            return tr("Invalid ATLauncher optional mod action.");
        }
        update();
        return {};
    }

    ATLauncher::PackInstallTask& m_task;
    QPointer<PackPrompts> m_prompts;
    AtlOptionalModListModel m_model;
    QString m_id;
};

bool validAtlVersion(const QString& version)
{
    // Prism uses this value as a path component in both the CDN URL and the local cache.
    static const QRegularExpression s_safeVersion(R"(\A[^/\\%?#:\p{Cc}]{1,128}\z)");
    return version != "." && version != ".." && !version.trimmed().isEmpty() && s_safeVersion.match(version).hasMatch();
}

void readAtlCatalog(const QByteArray& response,
                    const QString& query,
                    Atl::FilterModel::Sorting sort,
                    int offset,
                    const QString& projectId,
                    const QString& versionId,
                    const PackReply& reply)
{
    const auto document = QJsonDocument::fromJson(response);
    if (!document.isArray()) {
        reply({}, nullptr, QObject::tr("ATLauncher returned an invalid catalog."));
        return;
    }

    QList<ATLauncher::IndexedPack> matches;
    for (const auto& value : document.array()) {
        auto object = value.toObject();
        ATLauncher::IndexedPack pack{};
        if (!ATLauncher::loadIndexedPack(pack, object) || pack.id <= 0 || pack.system || pack.type != ATLauncher::PackType::Public ||
            pack.safeName == ".png") {
            continue;
        }
        pack.versions.removeIf([](const auto& version) { return !validAtlVersion(version.version); });
        if (pack.versions.isEmpty()) {
            continue;
        }

        const auto id = QString::number(pack.id);
        if (projectId.isEmpty()) {
            matches.append(std::move(pack));
            continue;
        }
        if (id != projectId) {
            continue;
        }

        if (!versionId.isEmpty()) {
            if (std::ranges::none_of(pack.versions, [&versionId](const auto& version) { return version.version == versionId; })) {
                reply({}, nullptr, QObject::tr("Unknown ATLauncher pack version."));
                return;
            }
            auto* task = new ATLauncher::PackInstallTask(new AtlInstallDefaults, pack.name, versionId);
            task->setOriginalName(pack.name, versionId);
            reply({}, task, {});
            return;
        }

        QJsonArray versions;
        for (const auto& version : pack.versions) {
            versions.append(QJsonObject{
                { "id", version.version },
                { "name", version.minecraft.isEmpty() ? version.version : version.version + " · " + version.minecraft },
                { "recommended", versions.isEmpty() },
            });
        }
        reply({ { "versions", versions }, { "description", pack.description } }, nullptr, {});
        return;
    }

    if (!projectId.isEmpty()) {
        reply({}, nullptr, QObject::tr("Unknown ATLauncher pack."));
        return;
    }

    reply(PackCatalogModel(matches).page<Atl::FilterModel>(query, sort, offset, 30), nullptr, {});
}

}  // namespace

void enableAtlPrompt(InstanceTask* task, PackPrompts& prompts)
{
    if (auto* atlTask = qobject_cast<ATLauncher::PackInstallTask*>(task)) {
        atlTask->setOptionalModsPrompt([atlTask, &prompts](const ATLauncher::PackVersion& version, QList<ATLauncher::VersionMod> mods) {
            new AtlOptionalModsPrompt(*atlTask, prompts, version, std::move(mods));
        });
    }
}

void atlCatalog(const QJsonObject& params, QObject* context, const PackReply& reply)
{
    static const QMap<QString, Atl::FilterModel::Sorting> s_sorts{
        { "popularity", Atl::FilterModel::ByPopularity },
        { "name", Atl::FilterModel::ByName },
        { "game-version", Atl::FilterModel::ByGameVersion },
    };
    const auto sort = s_sorts.constFind(params.value("sort").toString("popularity"));
    if (sort == s_sorts.cend()) {
        reply({}, nullptr, QObject::tr("Choose a supported ATLauncher sort."));
        return;
    }
    const auto query = params.value("query").toString().trimmed();
    const auto offset = params.contains("offset") ? params.value("offset").toInt(-1) : 0;
    const auto projectId = params.value("projectId").toString();
    const auto versionId = params.value("versionId").toString();
    bool validProjectId = false;
    const auto numericId = projectId.toInt(&validProjectId);
    if (offset < 0 || query.size() > 512 || (params.contains("query") && !params.value("query").isString()) ||
        (params.contains("projectId") && (!validProjectId || numericId <= 0 || QString::number(numericId) != projectId)) ||
        (params.contains("versionId") && (projectId.isEmpty() || !validAtlVersion(versionId)))) {
        reply({}, nullptr, QObject::tr("Invalid ATLauncher catalog request."));
        return;
    }

    auto* job = new NetJob("ATLauncher catalog", APPLICATION->network());
    job->setParent(context);
    job->setAskRetry(false);
    auto [action, response] = Net::ApiRequest::makeByteArray(QUrl(BuildConfig.ATL_DOWNLOAD_SERVER_URL + "launcher/json/packsnew.json"));
    job->addNetAction(action);
    QObject::connect(job, &NetJob::succeeded, job, [job, response, query, sort = *sort, offset, projectId, versionId, reply] {
        job->deleteLater();
        readAtlCatalog(*response, query, sort, offset, projectId, versionId, reply);
    });
    QObject::connect(job, &NetJob::failed, job, [job, reply](const QString& reason) {
        job->deleteLater();
        reply({}, nullptr, QObject::tr("Could not load the ATLauncher catalog. %1").arg(reason));
    });
    job->start();
}

}  // namespace Sheep

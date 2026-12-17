// SPDX-License-Identifier: GPL-3.0-only
#pragma once

#include <sys/stat.h>
#include <cstdint>
#include <memory>

#include <QCache>
#include <QHash>
#include <QPointer>
#include <QUrl>

#include "PackPrompts.h"
#include "RuntimeCatalog.h"

#include "InstanceTask.h"
#include "minecraft/MinecraftInstance.h"

namespace Sheep {

class InstanceLock {
   public:
    explicit InstanceLock(const QString& path);
    ~InstanceLock();
    bool acquired() const { return m_descriptor != -1; }
    int descriptor() const { return m_descriptor; }
    bool identity(struct stat& info) const;
    bool matches(const QString& path) const;

   private:
    Q_DISABLE_COPY(InstanceLock)
    int m_descriptor;
};

class Library : public QObject {
   public:
    using Reply = RuntimeCatalog::Reply;
    RuntimeCatalog catalog;
    PackPrompts prompts;
    bool staging() const { return m_creating || m_pendingEdits > 0; }
    static QJsonArray instances(bool withoutDays, const QJsonArray& customIcons);
    static QJsonArray groups();
    static QJsonObject groupIcons();
    static QJsonObject details(const QString& id, QString& error);
    static QJsonObject saveNotes(const QString& id, const QJsonObject& params, QString& error);
    static QJsonObject shortcutOptions(const QString& id, QString& error);
    static QJsonObject shortcut(const QString& id, const QJsonObject& params, QString& error);
    void editor(const QString& method, const QJsonObject& params, Reply reply);
    static std::shared_ptr<InstanceLock> lockInstance(const QString& id, QString& error);
    void packs(const QJsonObject& params, const Reply& reply);
    void packLogo(const QString& key, const Reply& reply);
    void ftbAppList(const QJsonObject& params, const Reply& reply);
    static QJsonObject creationRoots();
    void create(const QJsonObject& params, bool importPack, const Reply& reply);
    QJsonObject archiveOperation(const QString& operationId, bool cancel);
    static QString templateRevision();
#ifdef Q_OS_MACOS
    void managedPack(const QString& method, const QJsonObject& params, Reply reply);
#endif
    void copy(const QString& id, const QJsonObject& params, Reply reply);
    void exportArchive(const QString& id, const QJsonObject& params, Reply reply);
    QJsonObject rename(const QString& id, const QJsonObject& params, QString& error) const;
    QJsonObject remove(const QString& id, const QJsonObject& params, QString& error);
    static QString edit(const QString& id, const QJsonObject& params, const QString& method);
    QString editGroup(const QJsonObject& params, const QString& method) const;

   private:
#ifdef Q_OS_MACOS
    enum class PackAction : std::uint8_t { Preview, Update, Versions, Apply };
    void managedPack(PackAction action, const QJsonObject& params, Reply reply);
    bool offerModrinthDuplicate(const QJsonObject& params, bool importPack, const Reply& reply);
#endif
    struct PackLogo {
        QString base;
        QUrl url;
    };
    // Keep URL references for the scrollable catalog, including its last page.
    static constexpr int MaxPackOffset = 10000;
    QCache<QString, PackLogo> m_packLogos{ MaxPackOffset + 256 };
    QHash<QString, QList<Reply>> m_packLogoReplies;

    struct VersionDownload {
        QPointer<MinecraftInstance> instance;
        std::shared_ptr<InstanceLock> lock;
        Reply reply;
        Task::Ptr task;
        QList<Task::Ptr> steps;
        bool resolving = true;
        bool cancelRequested = false;
        qsizetype totalSteps = 0;
    };
    void startVersionDownload(MinecraftInstance* instance, Reply reply);
    void waitForVersionTask(Task* task, const QString& id);
    void nextVersionDownloadStep(const QString& id);
    void finishVersionDownload(const QString& id, const QString& error = {});
    QHash<QString, std::shared_ptr<VersionDownload>> m_versionDownloads;
    void createPack(const QJsonObject& params,
                    const QString& name,
                    const QString& group,
                    const QString& icon,
                    const QString& templateId,
                    const QString& root,
                    const Reply& reply);
    void stage(InstanceTask* task,
               const QString& name,
               const QString& group,
               const Reply& reply,
               const QString& icon = "default",
               const QString& creationRoot = {},
               bool interactive = false);
    struct TrashFailure {
        QString instance;
        QString uuid;
        QString path;
        QString token;
        dev_t device = 0;
        ino_t inode = 0;
        QByteArray configHash;
    };
    TrashFailure m_trashFailure;
    QString m_archiveOperationId;
    QPointer<InstanceTask> m_archiveImport;
    bool m_creating = false;
    int m_pendingEdits = 0;
};

}  // namespace Sheep

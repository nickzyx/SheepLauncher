// SPDX-License-Identifier: GPL-3.0-only
#pragma once

#include <memory>
#include <sys/types.h>

#include <QHash>

#include "RuntimeCatalog.h"

class InstanceTask;
class MinecraftInstance;

namespace Sheep {

class InstanceLock;

class Library : public QObject {
   public:
    using Reply = RuntimeCatalog::Reply;
    RuntimeCatalog catalog;
    bool staging() const { return creating || pendingEdits > 0; }
    QJsonArray instances(bool withoutDays) const;
    QJsonArray groups() const;
    QJsonObject groupIcons() const;
    QJsonObject details(const QString& id, QString& error) const;
    QJsonObject saveNotes(const QString& id, const QJsonObject& params, QString& error);
    QJsonObject shortcutOptions(const QString& id, QString& error) const;
    QJsonObject shortcut(const QString& id, const QJsonObject& params, QString& error);
    void editor(const QString& method, const QJsonObject& params, Reply reply);
    std::shared_ptr<InstanceLock> lockInstance(const QString& id, QString& error) const;
    void packs(const QJsonObject& params, Reply reply);
    QJsonObject creationRoots() const;
    void create(const QJsonObject& params, bool importPack, Reply reply);
    QString templateRevision() const;
    void managedPack(const QString& method, const QJsonObject& params, Reply reply);
    void copy(const QString& id, const QJsonObject& params, Reply reply);
    QJsonObject rename(const QString& id, const QJsonObject& params, QString& error);
    QJsonObject remove(const QString& id, const QJsonObject& params, QString& error);
    QString edit(const QString& id, const QJsonObject& params, const QString& method);
    QString editGroup(const QJsonObject& params, const QString& method);

   private:
    struct VersionDownload;
    void startVersionDownload(MinecraftInstance* instance, Reply reply);
    void nextVersionDownloadStep(const QString& id);
    void finishVersionDownload(const QString& id, const QString& error = {});
    QHash<QString, std::shared_ptr<VersionDownload>> versionDownloads;
    void createPack(const QJsonObject& params, const QString& name, const QString& group,
                    const QString& icon, const QString& templateId, const QString& root, Reply reply);
    void stage(InstanceTask* task, const QString& name, const QString& group, Reply reply, const QString& icon = "default",
               const QString& creationRoot = {});
    struct TrashFailure {
        QString instance;
        QString uuid;
        QString path;
        QString token;
        dev_t device = 0;
        ino_t inode = 0;
        QByteArray configHash;
    };
    TrashFailure trashFailure;
    bool creating = false;
    int pendingEdits = 0;
};

}  // namespace Sheep

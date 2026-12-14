// SPDX-License-Identifier: GPL-3.0-only

#pragma once

#include <QJsonObject>
#include <QList>
#include <QObject>
#include <functional>

#include "tasks/Task.h"

#include "minecraft/MinecraftInstance.h"

namespace Sheep {

class RuntimeCatalog : public QObject {
   public:
    using QObject::QObject;
    using Reply = std::function<void(QJsonObject result, QString error)>;

    void versions(Reply reply, bool refresh = false);
    static void javaList(const Reply& reply);
    void selectJava(const QString& path, Reply reply, bool preserveAutomatic = false);
    void testJava(const QJsonObject& params, Reply reply);
    void detectJava(bool managed, Reply reply);
    void removeJava(const QString& id, Reply reply);
    void javaDownloads(const QJsonObject& params, Reply reply);
    void pinnableJava(Reply reply);
    void javaCatalog(const QJsonObject& params, MinecraftInstance* instance, Reply reply);
    void downloadJava(const QJsonObject& params, Reply reply);
    void cancelJavaDownload(const QString& operationId, const Reply& reply);
    bool managingJava() const { return m_javaDownload; }

   private:
    QJsonObject m_lastVersions;
    Task::Ptr m_versionTask;
    QList<Reply> m_versionReplies;
    quint64 m_javaSelection = 0;
    bool m_javaDownload = false;
    QString m_javaDownloadId;
    Task::Ptr m_javaDownloadTask;
};

}  // namespace Sheep

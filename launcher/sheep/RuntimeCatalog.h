// SPDX-License-Identifier: GPL-3.0-only

#pragma once

#include <QJsonObject>
#include <QList>
#include <QObject>
#include <functional>

#include "tasks/Task.h"

namespace Sheep {

class RuntimeCatalog : public QObject {
   public:
    using QObject::QObject;
    using Reply = std::function<void(QJsonObject result, QString error)>;

    void versions(Reply reply, bool refresh = false);
    void javaList(Reply reply);
    void selectJava(const QString& path, Reply reply);

   private:
    QJsonObject m_lastVersions;
    Task::Ptr m_versionTask;
    QList<Reply> m_versionReplies;
    quint64 m_javaSelection = 0;
};

}

// SPDX-License-Identifier: GPL-3.0-only
#pragma once

#include <QElapsedTimer>
#include <QJsonObject>
#include <functional>

#include "InstanceTask.h"

namespace Sheep {
class PackPrompts : public QObject {
   public:
    using Respond = std::function<QString(const QJsonObject&)>;
    QString show(QJsonObject state, Respond respond);
    void update(const QString& id, QJsonObject state);
    void close(const QString& id);
    QJsonObject state() const;
    QString respond(const QJsonObject& params);
    void disconnectFrontend();
    void attach(InstanceTask* task);

   private:
    QString m_id;
    QJsonObject m_state;
    Respond m_respond;
    QElapsedTimer m_delay;
    bool m_disconnected = false;
};

void enableAtlPrompt(InstanceTask* task, PackPrompts& prompts);
}  // namespace Sheep

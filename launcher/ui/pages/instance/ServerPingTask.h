#pragma once

#include <QObject>
#include <QJsonObject>
#include <QString>

#include <tasks/Task.h>

class ServerPingTask : public Task {
    Q_OBJECT
   public:
    explicit ServerPingTask(QString domain, int port) : Task(), m_domain(domain), m_port(port) {}
    ~ServerPingTask() override = default;
    int m_outputOnlinePlayers = -1;
    QJsonObject statusResponse;
    qint64 responseMilliseconds = 0;

   private:
    QString m_domain;
    int m_port;

   protected:
    virtual void executeTask() override;
};

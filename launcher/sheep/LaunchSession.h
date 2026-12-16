// SPDX-License-Identifier: GPL-3.0-only

#pragma once

#include <QJsonObject>
#include <QJsonValue>
#include <QObject>
#include <QPointer>
#include <QTimer>
#include <functional>
#include <optional>
#include <utility>

#include "Accounts.h"
#include "LaunchController.h"
#include "launch/LaunchTask.h"
#include "minecraft/MinecraftInstance.h"
#include "tasks/Task.h"

namespace Sheep {

class LaunchSession : public QObject {
    Q_OBJECT

   public:
    explicit LaunchSession(MinecraftInstance* instance, Accounts& accounts, QJsonObject options, QObject* parent = nullptr);

    QString start();
    bool cancel();
    void frontendDisconnected();
    bool respond(const QString& promptId, const QJsonValue& response);

   signals:
    void launchEvent(const QJsonObject& payload);
    void finished();

   private:
    void observeLaunch(LaunchTask* launch);
    void observeStep(Task* step);
    void reportStarted(qint64 pid);
    void requestConfirmation(const QString& title, const QString& message, std::function<void(bool)> reply);
    void reportProgress();
    QString progressText(QString text) const;
    void finish(const QString& error = {});

    QPointer<MinecraftInstance> m_instance;
    Accounts& m_accounts;
    QJsonObject m_options;
    LaunchController* m_controller = nullptr;
    QPointer<Task> m_step;
    QPointer<LaunchTask> m_launch;
    QPointer<Task> m_currentStep;
    QList<TaskStepProgress> m_subtasks;
    std::optional<std::pair<qint64, qint64>> m_stepProgress;
    QTimer m_progressTimer;
    QJsonObject m_lastProgress;
    bool m_processStarted = false;
    QJsonObject m_accountRecovery;
    QString m_promptId;
    std::function<void(bool)> m_promptReply;
    bool m_profiled = false;
    bool m_reportedStarted = false;
    bool m_finished = false;
};

}  // namespace Sheep

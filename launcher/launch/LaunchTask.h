// SPDX-License-Identifier: GPL-3.0-only
/*
 *  Prism Launcher - Minecraft Launcher
 *  Copyright (C) 2022 Sefa Eyeoglu <contact@scrumplex.net>
 *
 *  This program is free software: you can redistribute it and/or modify
 *  it under the terms of the GNU General Public License as published by
 *  the Free Software Foundation, version 3.
 *
 *  This program is distributed in the hope that it will be useful,
 *  but WITHOUT ANY WARRANTY; without even the implied warranty of
 *  MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 *  GNU General Public License for more details.
 *
 *  You should have received a copy of the GNU General Public License
 *  along with this program.  If not, see <https://www.gnu.org/licenses/>.
 *
 * This file incorporates work covered by the following copyright and
 * permission notice:
 *
 *      Copyright 2013-2021 MultiMC Contributors
 *
 *      Authors: Orochimarufan <orochimarufan.x3@gmail.com>
 *
 *      Licensed under the Apache License, Version 2.0 (the "License");
 *      you may not use this file except in compliance with the License.
 *      You may obtain a copy of the License at
 *
 *          http://www.apache.org/licenses/LICENSE-2.0
 *
 *      Unless required by applicable law or agreed to in writing, software
 *      distributed under the License is distributed on an "AS IS" BASIS,
 *      WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 *      See the License for the specific language governing permissions and
 *      limitations under the License.
 */

#pragma once
#include <QObjectPtr.h>
#include <minecraft/MinecraftInstance.h>
#include <QProcess>
#include <functional>
#include "minecraft/launch/MinecraftLaunchOptions.h"
#include "LaunchStep.h"
#include "LogModel.h"
#include "MessageLevel.h"
#include "logs/LogParser.h"

class LaunchTask : public Task {
    Q_OBJECT
   protected:
    explicit LaunchTask(MinecraftInstance* instance, const MinecraftLaunchOptions& options);
    void init();

   public:
    enum State { NotStarted, Running, Waiting, Failed, Aborted, Finished };

   public: /* methods */
    static std::unique_ptr<LaunchTask> create(MinecraftInstance* inst, const MinecraftLaunchOptions& options = {});
    virtual ~LaunchTask() = default;

    void appendStep(shared_qobject_ptr<LaunchStep> step);
    void insertNextSteps(const QList<shared_qobject_ptr<LaunchStep>>& steps);
    void prependStep(shared_qobject_ptr<LaunchStep> step);
    void setCensorFilter(QMap<QString, QString> filter);

    MinecraftInstance* instance() { return m_instance; }

    void setPid(qint64 pid);

    void setProcessExitCode(int code) { m_exitCode = code; }
    int processExitCode() const { return m_exitCode; }
    const MinecraftLaunchOptions& options() const { return m_options; }
    const QMap<QString, QString>& checkedJavaSettings() const { return m_checkedJavaSettings; }
    QMap<QString, QString>& checkedJavaSettings() { return m_checkedJavaSettings; }

    using Confirmation = std::function<void(const QString& title, const QString& message, std::function<void(bool)> reply)>;
    void setConfirmationHandler(Confirmation handler) { m_confirmation = std::move(handler); }
    void requestConfirmation(const QString& title, const QString& message, std::function<void(bool)> reply);

    qint64 pid() { return m_pid; }

    /**
     * @brief prepare the process for launch (for multi-stage launch)
     */
    virtual void executeTask() override;

    /**
     * @brief launch the armed instance
     */
    void proceed();

    /**
     * @brief abort launch
     */
    bool abort() override;

    bool canAbort() const override;

    shared_qobject_ptr<LogModel> getLogModel();

   public:
    QStringList substituteVariables(QString& cmd, bool isLaunch = false) const;
    QString censorPrivateInfo(QString in);

   protected: /* methods */
    virtual void emitFailed(QString reason) override;
    virtual void emitSucceeded() override;
    void emitAborted() override;

   signals:
    /**
     * @brief emitted when the launch preparations are done
     */
    void readyForLaunch();
    void processStarted(qint64 pid);
    void stepStarted(Task* step);
    void logMessage(const QString& line, MessageLevel level);

    void requestProgress(Task* task);

    void requestLogging();

   public slots:
    void onLogLines(const QStringList& lines, MessageLevel defaultLevel = MessageLevel::Launcher);
    void onLogLine(QString line, MessageLevel defaultLevel = MessageLevel::Launcher);
    void onReadyForLaunch();
    void onStepFinished();
    void onProgressReportingRequested();

   private: /*methods */
    void finalizeSteps(bool successful, const QString& error);
    void startCurrentStep();
    void resetLaunchState();

   protected:
    bool parseXmlLogs(const QString& line, MessageLevel level);

   protected: /* data */
    MinecraftInstance* m_instance;
    shared_qobject_ptr<LogModel> m_logModel;
    QList<shared_qobject_ptr<LaunchStep>> m_steps;
    QMap<QString, QString> m_censorFilter;
    int currentStep = -1;
    State state = NotStarted;
    const MinecraftLaunchOptions m_options;
    QMap<QString, QString> m_checkedJavaSettings;
    Confirmation m_confirmation;
    bool m_cancelRequested = false;
    qint64 m_pid = -1;
    int m_exitCode = -1;
    LogParser m_stdoutParser;
    LogParser m_stderrParser;
};

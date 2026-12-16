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

#include "launch/LaunchTask.h"
#include <assert.h>
#include <QAnyStringView>
#include <QCoreApplication>
#include <QDebug>
#include <QDir>
#include <QStandardPaths>
#include <variant>
#include "Commandline.h"
#include "MessageLevel.h"
#include "tasks/Task.h"

void LaunchTask::init()
{
    m_instance->setRunning(true);
}

std::unique_ptr<LaunchTask> LaunchTask::create(MinecraftInstance* inst, const MinecraftLaunchOptions& options)
{
    auto task = std::unique_ptr<LaunchTask>(new LaunchTask(inst, options));
    task->init();
    return task;
}

LaunchTask::LaunchTask(MinecraftInstance* instance, const MinecraftLaunchOptions& options) : m_instance(instance), m_options(options) {}

void LaunchTask::setPid(qint64 pid)
{
    m_pid = pid;
    if (pid > 0) {
        emit processStarted(pid);
    }
}

void LaunchTask::requestConfirmation(const QString& title, const QString& message, std::function<void(bool)> reply)
{
    if (m_confirmation) {
        m_confirmation(title, message, std::move(reply));
    } else {
        reply(false);
    }
}

void LaunchTask::appendStep(shared_qobject_ptr<LaunchStep> step)
{
    m_steps.append(step);
}

void LaunchTask::insertNextSteps(const QList<shared_qobject_ptr<LaunchStep>>& steps)
{
    if (!isRunning() || m_cancelRequested) {
        return;
    }
    auto next = currentStep + 1;
    for (const auto& step : steps) {
        m_steps.insert(next++, step);
    }
}

void LaunchTask::prependStep(shared_qobject_ptr<LaunchStep> step)
{
    m_steps.prepend(step);
}

void LaunchTask::executeTask()
{
    m_instance->setCrashed(false);
    if (!m_steps.size()) {
        state = LaunchTask::Finished;
        emitSucceeded();
        return;
    }
    state = LaunchTask::Running;
    onStepFinished();
}

void LaunchTask::onReadyForLaunch()
{
    state = LaunchTask::Waiting;
    emit readyForLaunch();
}

void LaunchTask::onStepFinished()
{
    // initial -> just start the first step
    if (currentStep == -1) {
        currentStep++;
        startCurrentStep();
        return;
    }

    auto step = m_steps[currentStep];
    if (m_cancelRequested) {
        finalizeSteps(false, {});
        return;
    }
    if (step->wasSuccessful()) {
        // end?
        if (currentStep == m_steps.size() - 1) {
            finalizeSteps(true, QString());
        } else {
            currentStep++;
            startCurrentStep();
        }
    } else {
        finalizeSteps(false, step->failReason());
    }
}

void LaunchTask::startCurrentStep()
{
    auto step = m_steps[currentStep];
    emit stepStarted(step.get());
    step->start();
}

void LaunchTask::finalizeSteps(bool successful, const QString& error)
{
    for (auto step = currentStep; step >= 0; step--) {
        m_steps[step]->finalize();
    }
    if (m_cancelRequested) {
        state = LaunchTask::Aborted;
        emitAborted();
    } else if (successful) {
        state = LaunchTask::Finished;
        emitSucceeded();
    } else {
        state = LaunchTask::Failed;
        emitFailed(error);
    }
}

void LaunchTask::onProgressReportingRequested()
{
    state = LaunchTask::Waiting;
    emit requestProgress(m_steps[currentStep].get());
}

void LaunchTask::setCensorFilter(QMap<QString, QString> filter)
{
    m_censorFilter = filter;
}

QString LaunchTask::censorPrivateInfo(QString in)
{
    auto iter = m_censorFilter.begin();
    while (iter != m_censorFilter.end()) {
        in.replace(iter.key(), iter.value());
        iter++;
    }
    return in;
}

void LaunchTask::proceed()
{
    if (state != LaunchTask::Waiting) {
        return;
    }
    m_steps[currentStep]->proceed();
}

bool LaunchTask::canAbort() const
{
    switch (state) {
        case LaunchTask::Aborted:
        case LaunchTask::Failed:
        case LaunchTask::Finished:
            return false;
        case LaunchTask::NotStarted:
            return true;
        case LaunchTask::Running:
        case LaunchTask::Waiting: {
            auto step = m_steps[currentStep];
            return m_options.headless || step->canAbort();
        }
    }
    return false;
}

bool LaunchTask::abort()
{
    switch (state) {
        case LaunchTask::Aborted:
        case LaunchTask::Failed:
        case LaunchTask::Finished:
            return true;
        case LaunchTask::NotStarted: {
            state = LaunchTask::Aborted;
            emitAborted();
            return true;
        }
        case LaunchTask::Running:
        case LaunchTask::Waiting: {
            auto step = m_steps[currentStep];
            if (m_options.headless) {
                if (!m_cancelRequested) {
                    m_cancelRequested = true;
                    if (step->canAbort()) {
                        step->abort();
                    }
                }
                return true;
            }
            if (!step->canAbort()) {
                return false;
            }
            if (step->abort()) {
                state = LaunchTask::Aborted;
                return true;
            }
        }
        default:
            break;
    }
    return false;
}

shared_qobject_ptr<LogModel> LaunchTask::getLogModel()
{
    if (!m_logModel) {
        m_logModel.reset(new LogModel());
        m_logModel->setMaxLines(getConsoleMaxLines(m_instance->settings()));
        m_logModel->setStopOnOverflow(shouldStopOnConsoleOverflow(m_instance->settings()));
        // FIXME: should this really be here?
        m_logModel->setOverflowMessage(tr("Stopped watching the game log because the log length surpassed %1 lines.\n"
                                          "You may have to fix your mods because the game is still logging to files and"
                                          " likely wasting harddrive space at an alarming rate!")
                                           .arg(m_logModel->getMaxLines()));
    }
    return m_logModel;
}

bool LaunchTask::parseXmlLogs(const QString& line, MessageLevel level)
{
    LogParser* parser;
    switch (static_cast<MessageLevel::Enum>(level)) {
        case MessageLevel::StdErr:
            parser = &m_stderrParser;
            break;
        case MessageLevel::StdOut:
            parser = &m_stdoutParser;
            break;
        default:
            return false;
    }

    parser->appendLine(line);
    auto items = parser->parseAvailable();
    if (auto err = parser->getError(); err.has_value()) {
        auto& model = *getLogModel();
        const auto message = tr("[Log4j Parse Error] Failed to parse log4j log event: %1").arg(err.value().errMessage);
        model.append(MessageLevel::Error, message);
        emit logMessage(message, MessageLevel::Error);
        return false;
    }

    if (items.isEmpty())
        return true;

    auto model = getLogModel();
    for (const auto& item : items) {
        if (std::holds_alternative<LogParser::LogEntry>(item)) {
            auto entry = std::get<LogParser::LogEntry>(item);
            auto msg = QString("[%1] [%2/%3] [%4]: %5")
                           .arg(entry.timestamp.toString("HH:mm:ss"))
                           .arg(entry.thread)
                           .arg(entry.levelText)
                           .arg(entry.logger)
                           .arg(entry.message);
            msg = censorPrivateInfo(msg);
            model->append(entry.level, msg);
            emit logMessage(msg, entry.level);
        } else if (std::holds_alternative<LogParser::PlainText>(item)) {
            auto msg = std::get<LogParser::PlainText>(item).message;

            MessageLevel newLevel = MessageLevel::takeFromLine(msg);

            if (newLevel == MessageLevel::Unknown)
                newLevel = LogParser::guessLevel(line, model->previousLevel());

            msg = censorPrivateInfo(msg);

            model->append(newLevel, msg);
            emit logMessage(msg, newLevel);
        }
    }

    return true;
}

void LaunchTask::onLogLines(const QStringList& lines, MessageLevel defaultLevel)
{
    for (auto& line : lines) {
        onLogLine(line, defaultLevel);
    }
}

void LaunchTask::onLogLine(QString line, MessageLevel level)
{
    if (parseXmlLogs(line, level)) {
        return;
    }

    // censor private user info
    line = censorPrivateInfo(line);

    getLogModel()->append(level, line);
    emit logMessage(line, level);
}

void LaunchTask::emitSucceeded()
{
    resetLaunchState();
    Task::emitSucceeded();
}

void LaunchTask::emitFailed(QString reason)
{
    resetLaunchState();
    m_instance->setCrashed(true);
    Task::emitFailed(reason);
}

void LaunchTask::emitAborted()
{
    resetLaunchState();
    Task::emitAborted();
}

void LaunchTask::resetLaunchState()
{
    if (!m_checkedJavaSettings.isEmpty()) {
        m_checkedJavaSettings.clear();
        m_instance->updateRuntimeContext();
    }
    m_instance->setRunning(false);
}

QStringList LaunchTask::substituteVariables(QString& cmd, bool isLaunch) const
{
    return Commandline::process(cmd, isLaunch ? m_instance->createLaunchEnvironment() : m_instance->createEnvironment());
}

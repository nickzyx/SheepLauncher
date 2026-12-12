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

#include "LauncherPartLaunch.h"

#include <QFile>
#include <QFileInfo>
#include <QRegularExpression>
#include <QSaveFile>
#include <QStandardPaths>
#include <QTimer>

#include "Application.h"
#include "FileSystem.h"
#include "launch/LaunchTask.h"
#include "minecraft/MinecraftInstance.h"

#if defined(Q_OS_LINUX) && defined(ENABLE_GAMEMODE)
#include "gamemode_client.h"
#endif

namespace {
bool replaceWindowPreference(const QString& path, const QString& key, bool fullscreen, bool& changed)
{
    changed = false;
    if (!QFileInfo::exists(path)) {
        return true;
    }
    QFile file(path);
    if (!file.open(QIODevice::ReadOnly)) {
        return false;
    }
    const auto original = file.readAll();
    if (file.error() != QFileDevice::NoError) {
        return false;
    }
    file.close();

    const QString oldValue = fullscreen ? "false" : "true";
    const QString newValue = fullscreen ? "true" : "false";
    const QRegularExpression match(QString(R"(^(\h*%1\h*[:=]\h*)%2(?=\h*(?:[!#][^\r\n]*)?\r?$))").arg(key, oldValue),
                                   QRegularExpression::MultilineOption | QRegularExpression::CaseInsensitiveOption);
    // Match bytes without re-encoding any of the surrounding preferences.
    auto edited = QString::fromLatin1(original);
    if (!edited.contains(match)) {
        return true;
    }
    edited.replace(match, QStringLiteral("\\1") + newValue);

    QSaveFile replacement(path);
    const auto bytes = edited.toLatin1();
    if (!replacement.open(QIODevice::WriteOnly) || replacement.write(bytes) != bytes.size() || !replacement.commit()) {
        return false;
    }
    changed = true;
    return true;
}
}

LauncherPartLaunch::LauncherPartLaunch(LaunchTask* parent)
    : LaunchStep(parent)
    , m_process(parent->instance()->getJavaVersion().defaultsToUtf8() ? QStringConverter::Utf8 : QStringConverter::System)
{
    if (!parent->options().headless && parent->instance()->settings()->get("CloseAfterLaunch").toBool()) {
        static const QRegularExpression s_settingUser(".*Setting user.+", QRegularExpression::CaseInsensitiveOption);
        std::shared_ptr<QMetaObject::Connection> connection{ new QMetaObject::Connection };
        *connection =
            connect(&m_process, &LoggedProcess::log, this, [connection](const QStringList& lines, [[maybe_unused]] MessageLevel level) {
                qDebug() << lines;
                if (lines.filter(s_settingUser).length() != 0) {
                    APPLICATION->closeAllWindows();
                    disconnect(*connection);
                }
            });
    }

    connect(&m_process, &LoggedProcess::log, this, &LauncherPartLaunch::logLines);
    connect(&m_process, &LoggedProcess::stateChanged, this, &LauncherPartLaunch::on_state);
}

void LauncherPartLaunch::executeTask()
{
    QString jarPath = APPLICATION->getJarPath("NewLaunch.jar");
    if (jarPath.isEmpty()) {
        const char* reason = QT_TR_NOOP("Launcher library could not be found. Please check your installation.");
        emit logLine(tr(reason), MessageLevel::Fatal);
        emitFailed(reason);
        return;
    }

    auto* instance = m_parent->instance();

    QString legacyJarPath;
    if (instance->getLauncher() == "legacy" || instance->shouldApplyOnlineFixes()) {
        legacyJarPath = APPLICATION->getJarPath("NewLaunchLegacy.jar");
        if (legacyJarPath.isEmpty()) {
            const char* reason = QT_TR_NOOP("Legacy launcher library could not be found. Please check your installation.");
            emit logLine(tr(reason), MessageLevel::Fatal);
            emitFailed(reason);
            return;
        }
    }

    const auto& options = m_parent->options();
    auto windowSize = options.windowSize;
    if (options.headless && !windowSize.isValid()) {
        windowSize = QSize(instance->settings()->get("MinecraftWinWidth").toInt(),
                           instance->settings()->get("MinecraftWinHeight").toInt()).expandedTo(QSize(1, 1));
    }
    m_launchScript = instance->createLaunchScript(m_session, m_targetToJoin, windowSize);
    QStringList args = instance->javaArguments();
    args.append(options.javaArguments);
    QString allArgs = args.join(" ");
    emit logLine("Java arguments:\n  " + m_parent->censorPrivateInfo(allArgs) + "\n", MessageLevel::Launcher);

    auto javaPath = FS::ResolveExecutable(instance->launchJavaSetting("JavaPath"));
    auto environment = instance->createLaunchEnvironment();
    for (auto [key, value] : options.environment.asKeyValueRange()) {
        environment.insert(key, value);
    }
    m_process.setProcessEnvironment(environment);

    if (options.headless) {
        const QList<QPair<QString, QString>> preferences {
            {"options.txt", "fullscreen"},
            {"config/fullscreenfix.properties", "startInFullscreen"},
        };
        for (const auto& [relativePath, key] : preferences) {
            const auto path = QFileInfo(FS::PathCombine(instance->gameRoot(), relativePath)).canonicalFilePath();
            if (path.isEmpty()) {
                continue;
            }
            bool changed;
            if (!replaceWindowPreference(path, key, false, changed)) {
                emitFailed(tr("Could not apply windowed mode in %1.").arg(path));
                return;
            }
            if (changed) {
                m_windowPreferences.append({path, key});
            }
        }
    }

    // The desktop launcher can leave a game running when its console closes.
    m_process.setDetachable(!options.headless);

    auto classPath = instance->getClassPath();
    classPath.prepend(jarPath);

    if (!legacyJarPath.isEmpty()) {
        classPath.prepend(legacyJarPath);
    }

    auto natPath = instance->getNativePath();
#ifdef Q_OS_WIN
    natPath = FS::getPathNameInLocal8bit(natPath);
#endif
    args << "-Djava.library.path=" + natPath;

    args << "-cp";
#ifdef Q_OS_WIN
    QStringList processed;
    for (auto& item : classPath) {
        processed << FS::getPathNameInLocal8bit(item);
    }
    args << processed.join(';');
#else
    args << classPath.join(':');
#endif
    args << "org.prismlauncher.EntryPoint";

    qDebug() << args.join(' ');

    QString wrapperCommandStr = instance->getWrapperCommand().trimmed();
    if (!wrapperCommandStr.isEmpty()) {
        auto wrapperArgs = m_parent->substituteVariables(wrapperCommandStr);
        if (wrapperArgs.isEmpty()) {
            emitFailed(tr("The wrapper command is empty after expanding its arguments."));
            return;
        }
        auto wrapperCommand = wrapperArgs.takeFirst();
        auto realWrapperCommand = QStandardPaths::findExecutable(wrapperCommand);
        if (realWrapperCommand.isEmpty()) {
            const char* reason = QT_TR_NOOP("The wrapper command \"%1\" couldn't be found.");
            emit logLine(tr(reason).arg(wrapperCommand), MessageLevel::Fatal);
            emitFailed(QString(reason).arg(wrapperCommand));
            return;
        }
        emit logLine("Wrapper command is:\n" + wrapperCommandStr + "\n\n", MessageLevel::Launcher);
        args.prepend(javaPath);
        m_process.start(wrapperCommand, wrapperArgs + args);
    } else {
        m_process.start(javaPath, args);
    }

#if defined(Q_OS_LINUX) && defined(ENABLE_GAMEMODE)
    if (instance->settings()->get("EnableFeralGamemode").toBool() && APPLICATION->capabilities() & Application::SupportsGameMode) {
        auto pid = m_process.processId();
        if (pid != 0) {
            gamemode_request_start_for(static_cast<pid_t>(pid));
        }
    }
#endif
}

void LauncherPartLaunch::on_state(LoggedProcess::State state)
{
    switch (state) {
        case LoggedProcess::FailedToStart: {
            //: Error message displayed if instace can't start
            const char* reason = QT_TR_NOOP("Could not launch Minecraft: %1");
            emit logLine(tr(reason).arg(m_process.errorString()), MessageLevel::Fatal);
            emitFailed(QString(reason).arg(m_process.errorString()));
            return;
        }
        case LoggedProcess::Aborted:
        case LoggedProcess::Crashed: {
            m_parent->setPid(-1);
            m_parent->setProcessExitCode(m_process.exitCode());
            m_parent->instance()->setMinecraftRunning(false);
            emitFailed("Game crashed.");
            return;
        }
        case LoggedProcess::Finished: {
            auto* instance = m_parent->instance();
            if (!m_parent->options().headless && instance->settings()->get("CloseAfterLaunch").toBool()) {
                APPLICATION->showMainWindow();
            }

            m_parent->setPid(-1);
            m_parent->instance()->setMinecraftRunning(false);
            // if the exit code wasn't 0, report this as a crash
            auto exitCode = m_process.exitCode();
            m_parent->setProcessExitCode(exitCode);
            if (exitCode != 0) {
                emitFailed("Game crashed.");
                return;
            }
            // FIXME: make this work again
            //  m_postlaunchprocess.processEnvironment().insert("INST_EXITCODE", QString(exitCode));
            //  run post-exit
            emitSucceeded();
            break;
        }
        case LoggedProcess::Running:
            emit logLine(QString("Minecraft process ID: %1\n\n").arg(m_process.processId()), MessageLevel::Launcher);
            m_parent->setPid(m_process.processId());
            // send the launch script to the launcher part
            m_process.write(m_launchScript.toUtf8());

            mayProceed = true;
            emit readyForLaunch();
            break;
        default:
            break;
    }
}

void LauncherPartLaunch::setWorkingDirectory(const QString& wd)
{
    m_process.setWorkingDirectory(wd);
}

void LauncherPartLaunch::proceed()
{
    if (mayProceed) {
        m_parent->instance()->setMinecraftRunning(true);
        QString launchString("launch\n");
        m_process.write(launchString.toUtf8());
        mayProceed = false;
    }
}

bool LauncherPartLaunch::abort()
{
    if (mayProceed) {
        mayProceed = false;
        QString launchString("abort\n");
        m_process.write(launchString.toUtf8());
    } else {
        auto state = m_process.state();
        if (state == LoggedProcess::Running || state == LoggedProcess::Starting) {
            const auto selection = m_parent->options().environment.value("MINECRAFT_WORKSPACE_TAB_SELECTION");
            if (m_parent->options().headless && m_process.processId() > 0 && QFileInfo(selection).isAbsolute() &&
                QFileInfo(selection).isFile()) {
                // Ask the native agent to invoke the game's normal close handler first.
                QFile marker(selection + ".close-" + QString::number(m_process.processId()));
                if (marker.open(QIODevice::WriteOnly | QIODevice::NewOnly)) {
                    QTimer::singleShot(20000, &m_process, [this] {
                        if (m_process.state() == LoggedProcess::Running)
                            m_process.kill();
                    });
                    return true;
                }
            }
            m_process.kill();
        }
    }
    return true;
}

void LauncherPartLaunch::finalize()
{
    for (const auto& [path, key] : m_windowPreferences) {
        bool changed;
        if (!replaceWindowPreference(path, key, true, changed)) {
            emit logLine(tr("Could not restore the fullscreen preference in %1.").arg(path), MessageLevel::Warning);
        }
    }
    m_windowPreferences.clear();
}

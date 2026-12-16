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

#pragma once
#include <cstdint>
#include <memory>

#include <QPointer>
#include <tools/BaseProfiler.h>

#include "minecraft/MinecraftInstance.h"
#include "minecraft/auth/MinecraftAccount.h"
#include "minecraft/launch/MinecraftTarget.h"

#include "minecraft/launch/MinecraftLaunchOptions.h"

class InstanceWindow;

enum class LaunchDecision { Undecided, Continue, Abort };

class LaunchController : public Task {
    Q_OBJECT
   public:
    void executeTask() override;

    LaunchController();
    ~LaunchController() override = default;

    void setInstance(MinecraftInstance* instance) { m_instance = instance; }

    MinecraftInstance* instance() const { return m_instance; }

    void setLaunchMode(const LaunchMode mode) { m_wantedLaunchMode = mode; }

    void setOfflineName(const QString& offlineName) { m_offlineName = offlineName; }

    void setProfiler(BaseProfilerFactory* profiler) { m_profiler = profiler; }

    void setParentWidget(QWidget* widget) { m_parentWidget = widget; }

    void setTargetToJoin(MinecraftTarget::Ptr targetToJoin) { m_targetToJoin = std::move(targetToJoin); }

    void setAccountToUse(MinecraftAccountPtr accountToUse) { m_accountToUse = std::move(accountToUse); }

    void setHeadlessAccount(MinecraftAccountPtr account, MinecraftAccountPtr owner, bool pinned);

    QString id() const { return m_instance->id(); }

    void setLaunchOptions(MinecraftLaunchOptions options) { m_options = std::move(options); }

    bool abort() override;
    bool proceedWithProfiler(bool disableOnNextLaunch);

   signals:
    void launchTaskCreated(LaunchTask* task);
    void waitingForProfiler(const QString& name, const QString& message);
    void headlessAccountRecovery(const QString& accountId);

   private:
    void login();
    void loginHeadless();
    void completeHeadlessLogin(bool authenticated);
    void failHeadlessAccount(const QString& reason, const MinecraftAccountPtr& account = nullptr);
    bool headlessAccountMatches() const;
    void launchInstance();
    void decideAccount();
    LaunchDecision decideLaunchMode();
    bool askPlayDemo() const;
    QString askOfflineName(const QString& playerName, bool* ok = nullptr);
    bool reauthenticateAccount(const MinecraftAccountPtr& account, const QString& reason);

   private slots:
    void readyForLaunch();
    void failProfiler(const QString& message);

    void onSucceeded();
    void onFailed(QString reason);
    void onProgressRequested(Task* task) const;

   private:
    MinecraftLaunchOptions m_options;
    LaunchMode m_wantedLaunchMode = LaunchMode::Normal;
    LaunchMode m_actualLaunchMode = LaunchMode::Normal;
    BaseProfilerFactory* m_profiler = nullptr;
    QString m_profilerFailure;
    enum class ProfilerState : std::uint8_t { Idle, Starting, Waiting };
    ProfilerState m_profilerState = ProfilerState::Idle;
    QString m_offlineName;
    QPointer<MinecraftInstance> m_instance;
    QWidget* m_parentWidget = nullptr;
    InstanceWindow* m_console = nullptr;
    MinecraftAccountPtr m_accountToUse = nullptr;
    MinecraftAccountPtr m_headlessOwner;
    QString m_headlessAccountId;
    bool m_headlessAccountPinned = false;
    std::unique_ptr<UseLock> m_headlessAccountUse;
    AuthSessionPtr m_session = nullptr;
    LaunchTask* m_launcher = nullptr;
    MinecraftTarget::Ptr m_targetToJoin = nullptr;
};

// SPDX-License-Identifier: GPL-3.0-only
/*
 *  Prism Launcher - Minecraft Launcher
 *  Copyright (C) 2022 Sefa Eyeoglu <contact@scrumplex.net>
 *  Copyright (C) 2023 TheKodeToad <TheKodeToad@proton.me>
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

#include "LaunchController.h"
#include "Application.h"
#include "launch/steps/PrintServers.h"
#include "minecraft/auth/AccountData.h"
#include "minecraft/auth/AccountList.h"

#include "net/NetUtils.h"
#include "ui/InstanceWindow.h"
#include "ui/dialogs/CustomMessageBox.h"
#include "ui/dialogs/MSALoginDialog.h"
#include "ui/dialogs/ProfileSelectDialog.h"
#include "ui/dialogs/ProfileSetupDialog.h"
#include "ui/dialogs/ProgressDialog.h"

#include <QCheckBox>
#include <QInputDialog>
#include <QList>
#include <QPushButton>
#include <QRegularExpression>
#include <utility>

#include "BuildConfig.h"
#include "JavaCommon.h"
#include "launch/steps/TextPrint.h"
#include "tasks/Task.h"
#include "ui/dialogs/ChooseOfflineNameDialog.h"

namespace {
bool hasCurrentMinecraftToken(const Token& token)
{
    static const QRegularExpression tokenPattern(QStringLiteral("\\A[!-~]+\\z"));
    return token.validity == Validity::Certain && token.notAfter > QDateTime::currentDateTimeUtc() && token.token != "0" &&
           token.token != "-" && tokenPattern.match(token.token).hasMatch();
}
}

LaunchController::LaunchController() = default;

void LaunchController::setHeadlessAccount(MinecraftAccountPtr account, MinecraftAccountPtr owner, bool pinned)
{
    m_headlessOwner = std::move(owner);
    m_headlessAccountPinned = pinned;
    m_headlessAccountId = account ? account->profileId().toLower() : QString();
    m_accountToUse = std::move(account);
}

void LaunchController::executeTask()
{
    if (!m_instance) {
        emitFailed(tr("No instance specified!"));
        return;
    }

    const auto jvmArgs = m_instance->settings()->get("JvmArgs").toString();
    if (m_options.headless) {
        const auto argsError = JavaCommon::jvmArgsError(jvmArgs);
        if (!argsError.isEmpty()) {
            emitFailed(argsError);
            return;
        }
        loginHeadless();
        return;
    }

    if (!JavaCommon::checkJVMArgs(jvmArgs, m_parentWidget)) {
        emitFailed(tr("Invalid Java arguments specified. Please fix this first."));
        return;
    }

    login();
}

bool LaunchController::headlessAccountMatches() const
{
    const auto* accounts = APPLICATION->accounts();
    if (m_headlessOwner && m_headlessOwner != m_accountToUse) {
        const auto index = accounts ? accounts->findAccountByProfileId(m_headlessOwner->profileId()) : -1;
        if (index < 0 || accounts->at(index) != m_headlessOwner) {
            return false;
        }
    }
    if (m_headlessAccountPinned) {
        // A pinned launch is bound to a saved profile, even if the default changes during refresh.
        const int index = accounts && m_accountToUse ? accounts->findAccountByProfileId(m_headlessAccountId, Qt::CaseInsensitive) : -1;
        return index >= 0 && accounts->at(index) == m_accountToUse;
    }
    const auto current = accounts ? accounts->defaultAccount() : nullptr;
    return current == m_accountToUse && (!current || current->profileId().toLower() == m_headlessAccountId);
}

void LaunchController::loginHeadless()
{
    if (!headlessAccountMatches()) {
        emitFailed(tr("The active Minecraft account has changed. Choose the account again and retry."));
        return;
    }
    if (m_wantedLaunchMode == LaunchMode::Demo) {
        m_actualLaunchMode = LaunchMode::Demo;
        m_session = std::make_shared<AuthSession>();
        m_session->MakeDemo(m_offlineName, MinecraftAccount::uuidFromUsername(m_offlineName).toString(QUuid::Id128));
        launchInstance();
        return;
    }

    const auto clientId = APPLICATION->getMSAClientID();
    if (!m_accountToUse || !m_headlessOwner) {
        const auto reason = tr("Sign in with a Microsoft account that owns Minecraft: Java Edition to launch.");
        if (clientId.trimmed().isEmpty()) {
            emitFailed(reason);
        } else {
            failHeadlessAccount(reason);
        }
        return;
    }
    if (m_headlessOwner->accountType() != AccountType::MSA) {
        emitFailed(tr("Choose a Microsoft account that owns Minecraft: Java Edition."));
        return;
    }
    if (clientId.trimmed().isEmpty()) {
        emitFailed(tr("Microsoft sign-in is unavailable. Configure a Microsoft application client ID for SheepLauncher."));
        return;
    }
    auto refresh = m_headlessOwner->currentTask();
    if (!refresh) {
        const auto* data = m_headlessOwner->accountData();
        const auto state = m_headlessOwner->accountState();
        if (data->msaClientID != clientId || data->msaToken.refresh_token.isEmpty() || state == AccountState::Disabled ||
            state == AccountState::Expired || state == AccountState::Gone) {
            completeHeadlessLogin(false);
            return;
        }
        const bool explicitOffline = m_wantedLaunchMode == LaunchMode::Offline;
        if ((explicitOffline && state == AccountState::Offline) ||
            (state == AccountState::Online &&
             (explicitOffline || (!m_headlessOwner->shouldRefresh() && hasCurrentMinecraftToken(data->yggdrasilToken))))) {
            completeHeadlessLogin(true);
            return;
        }
        if (m_headlessOwner->isInUse()) {
            emitFailed(tr("Close the games using this Microsoft account before refreshing its Minecraft session."));
            return;
        }
        refresh = m_headlessOwner->refresh();
    }

    setStatus(tr("Refreshing the Microsoft account"));
    connect(APPLICATION->accounts(), &AccountList::defaultAccountChanged, this, [this] {
        if (isRunning() && !m_launcher && !headlessAccountMatches()) {
            emitFailed(tr("The active Minecraft account has changed. Choose the account again and retry."));
        }
    });
    // The account owns the shared refresh. Canceling this launch leaves it running for other launches.
    connect(refresh.get(), &Task::finished, this, [this, task = refresh.get()] {
        if (!isRunning()) {
            return;
        }
        if (task->getState() == State::AbortedByUser) {
            emitAborted();
        } else {
            completeHeadlessLogin(task->wasSuccessful());
        }
    });
    if (refresh->getState() == State::Inactive) {
        refresh->start();
    }
}

void LaunchController::completeHeadlessLogin(bool authenticated)
{
    if (!headlessAccountMatches()) {
        emitFailed(tr("The active Minecraft account has changed. Choose the account again and retry."));
        return;
    }
    if (!m_instance || !m_instance->canLaunch()) {
        emitFailed(tr("The requested Minecraft instance is unavailable or already running."));
        return;
    }
    const auto state = m_headlessOwner->accountState();
    const bool explicitOffline = m_wantedLaunchMode == LaunchMode::Offline;
    const bool offline = explicitOffline || m_accountToUse->accountType() == AccountType::Offline;
    const auto* data = m_headlessOwner->accountData();
    if (data->msaClientID != APPLICATION->getMSAClientID() || data->msaToken.refresh_token.isEmpty() || state == AccountState::Disabled ||
        state == AccountState::Expired || state == AccountState::Gone) {
        failHeadlessAccount(tr("The Microsoft account needs to be signed in again before launching Minecraft."), m_headlessOwner);
        return;
    }
    // As in decideLaunchMode, a network outage can use the saved owner's entitlement.
    // Never copy the owner's session into the offline player's game.
    const bool cachedOwner = offline && state == AccountState::Offline && m_headlessOwner->ownsMinecraft();
    if (!cachedOwner && (!authenticated || state != AccountState::Online)) {
        if (state == AccountState::Offline) {
            emitFailed(tr("Couldn't reach the account servers. Check your connection and try again."));
        } else {
            failHeadlessAccount(tr("Couldn't verify the Microsoft account. Try again or sign in again."), m_headlessOwner);
        }
        return;
    }

    if (!m_headlessOwner->ownsMinecraft() || (!cachedOwner && data->minecraftEntitlement.validity != Validity::Certain)) {
        failHeadlessAccount(tr("Sign in with a Microsoft account that owns Minecraft: Java Edition to launch."));
        return;
    }
    static const QRegularExpression profileNamePattern(QStringLiteral("\\A[A-Za-z0-9_]{1,16}\\z"));
    if ((!cachedOwner && data->minecraftProfile.validity != Validity::Certain) ||
        !profileNamePattern.match(data->minecraftProfile.name).hasMatch()) {
        failHeadlessAccount(tr("The Microsoft account is missing a valid Minecraft Java profile."), m_headlessOwner);
        return;
    }
    if (!explicitOffline && !cachedOwner && !hasCurrentMinecraftToken(data->yggdrasilToken)) {
        failHeadlessAccount(tr("The Microsoft account returned an invalid Minecraft session. Sign in again and retry."), m_headlessOwner);
        return;
    }

    m_actualLaunchMode = explicitOffline || cachedOwner ? LaunchMode::Offline : LaunchMode::Normal;
    m_session = std::make_shared<AuthSession>();
    m_session->launchMode = m_actualLaunchMode;
    m_accountToUse->fillSession(m_session);
    if (explicitOffline) {
        m_session->MakeOffline(m_offlineName);
    } else {
        m_headlessAccountUse = std::make_unique<UseLock>(m_accountToUse.get());
        connect(this, &Task::finished, this, [this] { m_headlessAccountUse.reset(); });
    }
    launchInstance();
}

void LaunchController::failHeadlessAccount(const QString& reason, const MinecraftAccountPtr& account)
{
    emit headlessAccountRecovery(account ? account->profileId().toLower() : QString());
    emitFailed(reason);
}

void LaunchController::decideAccount()
{
    if (m_accountToUse) {
        return;
    }

    // Select the account to use. If the instance has a specific account set, that will be used. Otherwise, the default account will be used
    auto* accounts = APPLICATION->accounts();
    const auto instanceAccountId = m_instance->settings()->get("InstanceAccountId").toString();
    const auto instanceAccountIndex = accounts->findAccountByProfileId(instanceAccountId);
    if (instanceAccountIndex == -1 || instanceAccountId.isEmpty()) {
        m_accountToUse = accounts->defaultAccount();
    } else {
        m_accountToUse = accounts->at(instanceAccountIndex);
    }

    if (!accounts->anyAccountIsValid()) {
        // Tell the user they need to log in at least one account in order to play.
        auto reply = CustomMessageBox::selectable(m_parentWidget, tr("No Accounts"),
                                                  tr("In order to play Minecraft, you must have at least one Microsoft "
                                                     "account which owns Minecraft logged in. "
                                                     "Would you like to open the account manager to add an account now?"),
                                                  QMessageBox::Information, QMessageBox::Yes | QMessageBox::No)
                         ->exec();

        if (reply == QMessageBox::Yes) {
            // Open the account manager.
            APPLICATION->ShowGlobalSettings(m_parentWidget, "accounts");
        } else if (reply == QMessageBox::No) {
            // Do not open "profile select" dialog.
            return;
        }
    }

    if (!m_accountToUse && accounts->anyAccountIsValid()) {
        // If no default account is set, ask the user which one to use.
        ProfileSelectDialog selectDialog(tr("Which account would you like to use?"), ProfileSelectDialog::GlobalDefaultCheckbox,
                                         m_parentWidget);

        selectDialog.exec();

        // Launch the instance with the selected account.
        m_accountToUse = selectDialog.selectedAccount();

        // If the user said to use the account as default, do that.
        if (selectDialog.useAsGlobalDefault() && m_accountToUse) {
            accounts->setDefaultAccount(m_accountToUse);
        }
    }
}

LaunchDecision LaunchController::decideLaunchMode()
{
    if (!m_accountToUse || m_wantedLaunchMode == LaunchMode::Demo) {
        m_actualLaunchMode = LaunchMode::Demo;
        return LaunchDecision::Continue;
    }

    const auto* accounts = APPLICATION->accounts();
    MinecraftAccountPtr accountToCheck = nullptr;

    if (m_accountToUse->accountType() != AccountType::Offline) {
        accountToCheck = m_accountToUse->ownsMinecraft() ? m_accountToUse : nullptr;
    } else if (const auto defaultAccount = accounts->defaultAccount(); defaultAccount && defaultAccount->ownsMinecraft()) {
        accountToCheck = defaultAccount;
    } else {
        for (int i = 0; i < accounts->count(); i++) {
            if (const auto account = accounts->at(i); account->ownsMinecraft()) {
                accountToCheck = account;
                break;
            }
        }
    }

    if (!accountToCheck) {
        m_actualLaunchMode = LaunchMode::Demo;
        return LaunchDecision::Continue;
    }

    auto state = accountToCheck->accountState();
    const bool needsRefresh =
        m_wantedLaunchMode == LaunchMode::Normal && (state == AccountState::Offline || accountToCheck->shouldRefresh());
    if (state == AccountState::Unchecked || state == AccountState::Errored || needsRefresh) {
        accountToCheck->refresh();
        state = AccountState::Working;
    }

    if (state == AccountState::Working) {
        // refresh is in progress, we need to wait for it to finish to proceed.
        ProgressDialog progDialog(m_parentWidget);
        progDialog.showSkipButton();

        // TODO: this relies on tasks' synchronous signal dispatching nature
        // TODO: meaning currentTask can't complete and become null while this code is running
        // TODO: this code will produce a race condition when tasks become fully async
        auto task = accountToCheck->currentTask();
        progDialog.execWithTask(task.get());

        if (task->getState() == State::AbortedByUser) {
            return LaunchDecision::Abort;
        }

        state = accountToCheck->accountState();
    }

    QString reauthReason;
    switch (state) {
        case AccountState::Errored:
            reauthReason = tr("An error occurred while refreshing '%1'").arg(accountToCheck->profileName());
            break;
        case AccountState::Expired:
            reauthReason = tr("'%1' has expired and needs to be reauthenticated").arg(accountToCheck->profileName());
            break;
        case AccountState::Disabled:
            reauthReason = tr("The launcher's client identification has changed");
            break;
        case AccountState::Gone:
            reauthReason = tr("'%1' no longer exists on the servers").arg(accountToCheck->profileName());
            break;
        default:
            m_actualLaunchMode =
                state == AccountState::Online && m_wantedLaunchMode == LaunchMode::Normal ? LaunchMode::Normal : LaunchMode::Offline;
            return LaunchDecision::Continue;  // All good to go
    }

    if (reauthenticateAccount(accountToCheck, reauthReason)) {
        return LaunchDecision::Undecided;
    }

    return LaunchDecision::Abort;
}

bool LaunchController::askPlayDemo() const
{
    QMessageBox box(m_parentWidget);
    box.setWindowTitle(tr("Play demo?"));
    QString text = m_accountToUse
                       ? tr("This account does not own Minecraft.\nYou need to purchase the game first to play the full version.")
                       : tr("No account was selected for launch.");
    text += tr("\n\nDo you want to play the demo?");
    box.setText(text);
    box.setIcon(QMessageBox::Warning);
    const auto* demoButton = box.addButton(tr("Play Demo"), QMessageBox::ButtonRole::YesRole);
    auto* cancelButton = box.addButton(tr("Cancel"), QMessageBox::ButtonRole::NoRole);
    box.setDefaultButton(cancelButton);

    box.exec();
    return box.clickedButton() == demoButton;
}

QString LaunchController::askOfflineName(const QString& playerName, bool* ok)
{
    if (ok != nullptr) {
        *ok = false;
    }

    QString title, message;
    title = tr("Player name");
    switch (m_actualLaunchMode) {
        case LaunchMode::Normal:
            Q_ASSERT(false);
            return "";
        case LaunchMode::Demo:
            message = tr("Choose your demo mode player name");
            break;
        case LaunchMode::Offline:
            if (m_wantedLaunchMode == LaunchMode::Normal) {
                auto netErr = m_accountToUse->accountData()->networkError;
                if (Net::isServerError(netErr)) {
                    title = tr("Auth servers offline");
                    message = tr("The Minecraft authentication servers are currently unavailable, launching in offline mode.\n\n");
                } else {
                    title = tr("No internet connection");
                    message = tr("You are not connected to the Internet, launching in offline mode.\n\n");
                }
            }
            message += tr("Choose your offline mode player name");
            break;
    }

    const QString lastOfflinePlayerName = APPLICATION->settings()->get("LastOfflinePlayerName").toString();
    QString usedname = lastOfflinePlayerName.isEmpty() ? playerName : lastOfflinePlayerName;

    ChooseOfflineNameDialog dialog(message, m_parentWidget);
    dialog.setWindowTitle(title);
    dialog.setUsername(usedname);
    if (dialog.exec() != QDialog::Accepted) {
        return {};
    }

    usedname = dialog.getUsername();
    APPLICATION->settings()->set("LastOfflinePlayerName", usedname);

    if (ok != nullptr) {
        *ok = true;
    }
    return usedname;
}

void LaunchController::login()
{
    decideAccount();

    LaunchDecision decision = decideLaunchMode();
    while (decision == LaunchDecision::Undecided) {
        decision = decideLaunchMode();
    }
    if (decision == LaunchDecision::Abort) {
        emitAborted();
        return;
    }

    if (m_actualLaunchMode == LaunchMode::Demo) {
        if (m_wantedLaunchMode == LaunchMode::Demo || askPlayDemo()) {
            bool ok = false;
            auto name = askOfflineName("Player", &ok);
            if (ok) {
                m_session = std::make_shared<AuthSession>();
                m_session->MakeDemo(name, MinecraftAccount::uuidFromUsername(name).toString(QUuid::Id128));
                launchInstance();
                return;
            }
        }

        emitFailed(tr("No account selected for launch"));
        return;
    }

    m_session = std::make_shared<AuthSession>();
    m_session->launchMode = m_actualLaunchMode;
    m_accountToUse->fillSession(m_session);

    if (m_accountToUse->accountType() != AccountType::Offline) {
        if (m_actualLaunchMode == LaunchMode::Normal && !m_accountToUse->hasProfile()) {
            // Now handle setting up a profile name here...
            if (ProfileSetupDialog dialog(m_accountToUse, m_parentWidget); dialog.exec() != QDialog::Accepted) {
                emitAborted();
                return;
            }
        }

        if (m_actualLaunchMode == LaunchMode::Offline && m_accountToUse->accountType() != AccountType::Offline) {
            bool ok = false;
            QString name = m_offlineName;
            if (name.isEmpty()) {
                name = askOfflineName(m_session->player_name, &ok);
                if (!ok) {
                    emitAborted();
                    return;
                }
            }
            m_session->MakeOffline(name);
        }
    }

    launchInstance();
}

bool LaunchController::reauthenticateAccount(const MinecraftAccountPtr& account, const QString& reason)
{
    auto button = QMessageBox::warning(
        m_parentWidget, tr("Account refresh failed"), tr("%1. Do you want to reauthenticate this account?").arg(reason),
        QMessageBox::StandardButton::Yes | QMessageBox::StandardButton::No, QMessageBox::StandardButton::Yes);
    if (button == QMessageBox::StandardButton::Yes) {
        auto* accounts = APPLICATION->accounts();
        const bool isDefault = accounts->defaultAccount() == account;
        if (account->accountType() == AccountType::MSA) {
            auto newAccount = MSALoginDialog::newAccount(m_parentWidget);

            if (newAccount != nullptr) {
                accounts->removeAccount(accounts->index(accounts->findAccountByProfileId(account->profileId())));
                accounts->addAccount(newAccount);

                if (isDefault) {
                    accounts->setDefaultAccount(newAccount);
                }

                if (m_accountToUse == account) {
                    m_accountToUse = nullptr;
                    decideAccount();
                }
                return true;
            }
        }
    }

    return false;
}

void LaunchController::launchInstance()
{
    Q_ASSERT(m_instance != nullptr);
    Q_ASSERT(m_session.get() != nullptr);

    if (!m_instance->reloadSettings()) {
        if (!m_options.headless) {
            QMessageBox::critical(m_parentWidget, tr("Error!"), tr("Couldn't load the instance profile."));
        }
        emitFailed(tr("Couldn't load the instance profile."));
        return;
    }

    m_launcher = m_instance->createLaunchTask(m_session, m_targetToJoin, m_options);
    if (!m_launcher) {
        emitFailed(tr("Couldn't instantiate a launcher."));
        return;
    }

    const auto* console = qobject_cast<InstanceWindow*>(m_parentWidget);
    const auto showConsole = m_instance->settings()->get("ShowConsole").toBool();
    if (!m_options.headless && !console && showConsole) {
        APPLICATION->showInstanceWindow(m_instance);
    }
    connect(m_launcher, &LaunchTask::readyForLaunch, this, &LaunchController::readyForLaunch);
    connect(m_launcher, &LaunchTask::succeeded, this, &LaunchController::onSucceeded);
    connect(m_launcher, &LaunchTask::failed, this, &LaunchController::onFailed);
    connect(m_launcher, &LaunchTask::aborted, this, [this] {
        if (m_profilerFailure.isEmpty()) {
            emitAborted();
        } else {
            emitFailed(m_profilerFailure);
        }
    });
    connect(m_launcher, &LaunchTask::requestProgress, this, &LaunchController::onProgressRequested);

    // Prepend Online and Auth Status
    QString online_mode;
    if (m_actualLaunchMode == LaunchMode::Normal) {
        online_mode = "online";

        // Prepend Server Status
        const QStringList servers = { "login.microsoftonline.com", "session.minecraft.net", "textures.minecraft.net", "api.mojang.com" };

        m_launcher->prependStep(makeShared<PrintServers>(m_launcher, servers));
    } else {
        online_mode = m_actualLaunchMode == LaunchMode::Demo ? "demo" : "offline";
    }

    m_launcher->prependStep(makeShared<TextPrint>(m_launcher, "Launched instance in " + online_mode + " mode\n", MessageLevel::Launcher));

    // Prepend Version
    {
        auto versionString = QString("%1 version: %2 (%3)")
                                 .arg(BuildConfig.LAUNCHER_DISPLAYNAME, BuildConfig.printableVersionString(), BuildConfig.BUILD_PLATFORM);
        m_launcher->prependStep(makeShared<TextPrint>(m_launcher, versionString + "\n", MessageLevel::Launcher));
    }
    emit launchTaskCreated(m_launcher);
    m_launcher->start();
}

void LaunchController::readyForLaunch()
{
    if (!m_profiler) {
        m_launcher->proceed();
        return;
    }

    QString error;
    if (m_options.headless) {
        m_profilerState = ProfilerState::Starting;
        if (!m_profiler->checkForLaunch(&error)) {
            failProfiler(error);
            return;
        }
        auto* profiler = m_profiler->createProfiler(m_instance, this);
        connect(profiler, &BaseProfiler::readyToLaunch, this, [this](const QString& message) {
            if (m_profilerState != ProfilerState::Starting) {
                return;
            }
            m_profilerState = ProfilerState::Waiting;
            emit waitingForProfiler(m_profiler->name(), message);
        });
        connect(profiler, &BaseProfiler::abortLaunch, this, &LaunchController::failProfiler);
        profiler->beginProfiling(m_launcher);
        return;
    }

    if (!m_profiler->check(&error)) {
        m_launcher->abort();
        emitFailed("Profiler startup failed!");
        QMessageBox::critical(m_parentWidget, tr("Error!"), tr("Profiler check for %1 failed: %2").arg(m_profiler->name(), error));
        return;
    }
    BaseProfiler* profilerInstance = m_profiler->createProfiler(m_launcher->instance(), this);

    connect(profilerInstance, &BaseProfiler::readyToLaunch, this, [this](const QString& message) {
        QMessageBox msg(m_parentWidget);
        msg.setText(tr("The game launch is delayed until you press the "
                       "button. This is the right time to setup the profiler, as the "
                       "profiler server is running now.\n\n%1")
                        .arg(message));
        msg.setWindowTitle(tr("Waiting."));
        msg.setIcon(QMessageBox::Information);
        msg.setCheckBox(new QCheckBox(tr("Disable profiler on next launch"), &msg));
        msg.addButton(tr("&Launch"), QMessageBox::AcceptRole);
        msg.exec();

        if (msg.checkBox()->isChecked()) {
            m_launcher->instance()->settings()->set("Profiler", "");
        }

        m_launcher->proceed();
    });
    connect(profilerInstance, &BaseProfiler::abortLaunch, this, [this](const QString& message) {
        QMessageBox msg;
        msg.setText(tr("Couldn't start the profiler: %1").arg(message));
        msg.setWindowTitle(tr("Error"));
        msg.setIcon(QMessageBox::Critical);
        msg.addButton(QMessageBox::Ok);
        msg.setModal(true);
        msg.exec();
        m_launcher->abort();
        emitFailed("Profiler startup failed!");
    });
    profilerInstance->beginProfiling(m_launcher);
}

bool LaunchController::proceedWithProfiler(bool disableOnNextLaunch)
{
    if (m_profilerState != ProfilerState::Waiting || !isRunning()) {
        return false;
    }
    m_profilerState = ProfilerState::Idle;
    if (disableOnNextLaunch) {
        m_instance->settings()->set("Profiler", "");
    }
    m_launcher->proceed();
    return true;
}

void LaunchController::failProfiler(const QString& message)
{
    if (isRunning() && m_profilerState != ProfilerState::Idle) {
        m_profilerState = ProfilerState::Idle;
        m_profilerFailure = tr("Couldn't start %1: %2").arg(m_profiler->name(), message);
        m_launcher->abort();
    }
}

void LaunchController::onSucceeded()
{
    emitSucceeded();
}

void LaunchController::onFailed(QString reason)
{
    if (m_options.headless) {
        emitFailed(m_launcher->censorPrivateInfo(reason));
        return;
    }
    if (m_instance->settings()->get("ShowConsoleOnError").toBool()) {
        APPLICATION->showInstanceWindow(m_instance, "console");
    }
    emitFailed(std::move(reason));
}

void LaunchController::onProgressRequested(Task* task) const
{
    if (m_options.headless) {
        m_launcher->proceed();
        return;
    }
    ProgressDialog progDialog(m_parentWidget);
    progDialog.showSkipButton();
    m_launcher->proceed();
    progDialog.execWithTask(task);
}

bool LaunchController::abort()
{
    if (!m_launcher) {
        if (m_options.headless && isRunning()) {
            emitAborted();
        }
        return true;
    }
    if (m_options.headless) {
        m_profilerState = ProfilerState::Idle;
        return m_launcher->abort();
    }
    if (!m_launcher->canAbort()) {
        return false;
    }
    auto response = CustomMessageBox::selectable(m_parentWidget, tr("Kill Minecraft?"),
                                                 tr("This can cause the instance to get corrupted and should only be used if Minecraft "
                                                    "is frozen for some reason"),
                                                 QMessageBox::Question, QMessageBox::Yes | QMessageBox::No, QMessageBox::Yes)
                        ->exec();
    if (response == QMessageBox::Yes) {
        return m_launcher->abort();
    }
    return false;
}

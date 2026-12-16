// SPDX-License-Identifier: GPL-3.0-only

#include "LaunchSession.h"

#include <QCoreApplication>
#include <QFileInfo>
#include <QJsonArray>
#include <QRegularExpression>
#include <QTimer>
#include <QUrl>
#include <QUuid>
#include <algorithm>
#include <cmath>
#include <limits>
#include <utility>

#include "Accounts.h"
#include "Application.h"
#include "InstanceSettings.h"
#include "LaunchController.h"
#include "launch/LaunchTask.h"
#include "minecraft/MinecraftInstance.h"
#include "minecraft/auth/AccountList.h"
#include "settings/SettingsObject.h"

namespace Sheep {

LaunchSession::LaunchSession(MinecraftInstance* instance, Accounts& accounts, QJsonObject options, QObject* parent)
    : QObject(parent), m_instance(instance), m_accounts(accounts), m_options(std::move(options))
{
    // Limit IPC and frontend updates when many downloads report at once.
    m_progressTimer.setSingleShot(true);
    m_progressTimer.setInterval(80);
    connect(&m_progressTimer, &QTimer::timeout, this, &LaunchSession::reportProgress);
}

QString LaunchSession::start()
{
    if (m_controller || m_finished) {
        return tr("This launch request has already started.");
    }
    if (!m_instance || !m_instance->canLaunch()) {
        return tr("The requested Minecraft instance is unavailable or already running.");
    }

    const auto offlineName = m_options.value("offlineName");
    if (!offlineName.isUndefined() && (!offlineName.isString() || !Accounts::validOfflineName(offlineName.toString()))) {
        return tr("Use 3–16 letters, numbers or underscores for the offline name.");
    }
    if (!offlineName.isUndefined() && m_options.contains("username")) {
        return tr("Use offlineName for an offline launch.");
    }

    const auto* accounts = APPLICATION->accounts();
    auto account = accounts ? accounts->defaultAccount() : nullptr;
    const auto activeId = account ? account->profileId().toLower() : QString();
    const auto requestedId = m_options.value("accountId");
    if (!requestedId.isUndefined() && !requestedId.isString()) {
        return tr("accountId must be a string.");
    }
    const bool shortcutAccount = m_options.contains("profileId");
    auto pinnedAccount =
        shortcutAccount ? std::optional(m_options.value("profileId").toString().toLower()) : instanceAccountId(*m_instance);
    const auto chosen = m_options.value("chosenProfileId");
    const auto remember = m_options.value("rememberAccount");
    if ((!remember.isUndefined() && !remember.isBool()) || (remember.toBool() && chosen.isUndefined())) {
        return tr("Choose an account before setting the launcher default.");
    }
    if (!chosen.isUndefined()) {
        if (!chosen.isString() || chosen.toString().isEmpty()) {
            return tr("Choose a signed-in Minecraft account.");
        }
        if (pinnedAccount || account || m_accounts.demoSelected()) {
            return tr("The launch account preferences have changed. Launch the instance again.");
        }
        pinnedAccount = chosen.toString().toLower();
    }
    if (pinnedAccount) {
        const auto& profileId = *pinnedAccount;
        const int index = accounts && !profileId.isEmpty() ? accounts->findAccountByProfileId(profileId, Qt::CaseInsensitive) : -1;
        account = index >= 0 ? accounts->at(index) : nullptr;
        if (!chosen.isUndefined() && !m_accounts.canChooseForLaunch(account)) {
            return tr("The chosen Minecraft account is unavailable. Choose a signed-in account and retry.");
        }
        if (!account) {
            return shortcutAccount ? tr("The shortcut account is unavailable. Sign in to that account and retry.")
                                   : tr("The account selected for this instance is unavailable. Choose a saved account in instance "
                                        "settings or use the launcher account.");
        }
    } else if (!requestedId.isUndefined() && requestedId.toString() != activeId) {
        return tr("The active Minecraft account has changed. Choose the account again and retry.");
    }

    auto mode = offlineName.isUndefined() ? LaunchMode::Normal : LaunchMode::Offline;
    auto launchName = offlineName.toString();
    if (account) {
        static const QRegularExpression s_profileIdPattern(QStringLiteral("\\A[0-9a-f]{32}\\z"));
        if (!s_profileIdPattern.match(account->profileId().toLower()).hasMatch() || account->profileId() == QString(32, '0')) {
            return tr("The active account has no valid Microsoft Minecraft profile. Sign in again and retry.");
        }
        if (m_options.contains("username")) {
            return tr("The active account supplies the Minecraft username.");
        }
    } else if (mode == LaunchMode::Normal && m_accounts.demoSelected()) {
        mode = LaunchMode::Demo;
        launchName = m_options.value("username").toString("SheepDemo");
        static const QRegularExpression s_usernamePattern(QStringLiteral("\\A[A-Za-z0-9_]{1,16}\\z"));
        if ((m_options.contains("username") && !m_options.value("username").isString()) ||
            !s_usernamePattern.match(launchName).hasMatch()) {
            return tr("The demo username must contain one to sixteen letters, digits, or underscores.");
        }
    }

    MinecraftLaunchOptions options;
    options.headless = true;

    if (m_options.contains("javaPath")) {
        options.javaPath = m_options.value("javaPath").toString();
        const QFileInfo java(options.javaPath);
        if (!java.isAbsolute() || !java.isFile() || !java.isExecutable()) {
            return tr("javaPath must point to an executable Java binary.");
        }
    }

    if (m_options.contains("agentPath")) {
        const auto agentPath = m_options.value("agentPath").toString();
        const QFileInfo agent(agentPath);
        if (!agent.isAbsolute() || !agent.isFile() || !agent.isReadable() || agentPath.contains('=') || agentPath.contains(QChar::Null)) {
            return tr("agentPath must point to a readable native agent file.");
        }
        const auto windowId = m_options.value("windowId").toInteger(-1);
        const auto frontendPid = m_options.value("frontendPid").toInteger(-1);
        const auto topInset = m_options.value("topInset").toDouble(-1);
        constexpr auto maxUInt32 = std::numeric_limits<quint32>::max();
        if (windowId <= 0 || std::cmp_greater(windowId, maxUInt32) || frontendPid <= 0 || std::cmp_greater(frontendPid, maxUInt32) ||
            topInset < 0 || !std::isfinite(topInset)) {
            return tr("A native window agent requires windowId, frontendPid, and topInset.");
        }

        options.javaArguments = {
            QStringLiteral("-Duser.language=en"),
            QStringLiteral("-Dapple.awt.UIElement=true"),
            QStringLiteral("-agentpath:%1=%2,%3,%4")
                .arg(agentPath, QString::number(windowId), QString::number(frontendPid), QString::number(topInset, 'f', 6)),
        };
    }

    if (m_options.contains("width") || m_options.contains("height")) {
        const auto width = m_options.value("width").toInt();
        const auto height = m_options.value("height").toInt();
        if (width <= 0 || height <= 0) {
            return tr("width and height must both be positive integers.");
        }
        options.windowSize = QSize(width, height);
    }

    const auto environment = m_options.value("env");
    if (!environment.isUndefined() && !environment.isObject()) {
        return tr("env must be an object containing string values.");
    }
    const auto envObject = environment.toObject();
    for (auto iter = envObject.constBegin(); iter != envObject.constEnd(); ++iter) {
        const auto key = iter.key();
        const auto value = iter.value().toString();
        if (key != "MINECRAFT_WORKSPACE_TAB_SELECTION" || !iter.value().isString() || value.contains(QChar::Null)) {
            return tr("Invalid environment variable in the launch request.");
        }
        options.environment.insert(key, value);
    }

    if (m_options.contains("agentPath")) {
        options.environment.insert("MINECRAFT_WORKSPACE_BACKEND_PID", QString::number(QCoreApplication::applicationPid()));
    }

    MinecraftTarget::Ptr quickPlay;
    if (m_options.contains("quickPlay")) {
        const auto target = m_options.value("quickPlay").toObject();
        const auto type = target.value("type").toString();
        const auto value = target.value("value").toString();
        if ((type != "server" && type != "world") || value.trimmed().isEmpty() || value.contains('\r') || value.contains('\n') ||
            value.contains(QChar::Null)) {
            return tr("quickPlay requires a server address or a world name.");
        }
        if (type == "world") {
            const QFileInfo saves(m_instance->gameRoot() + "/saves");
            const QFileInfo world(saves.absoluteFilePath() + "/" + value);
            const QFileInfo level(world.absoluteFilePath() + "/level.dat");
            if (value == "." || value == ".." || value.contains('/') || value.contains('\\') || saves.isSymLink() || world.isSymLink() ||
                level.isSymLink() || !level.isFile()) {
                return tr("Choose an existing world in this instance's saves folder.");
            }
        }
        quickPlay = std::make_shared<MinecraftTarget>(MinecraftTarget::parse(value, type == "world"));
    }

    auto owner = account;
    if (account && account->accountType() == AccountType::Offline) {
        owner = m_accounts.offlineOwner(true);
    }

    const auto profilerKey = m_instance->settings()->get("Profiler").toString();
    const auto profiler = profilerKey == "jprofiler" || profilerKey == "jvisualvm" ? APPLICATION->profilers().value(profilerKey) : nullptr;
    if (profiler) {
        QString error;
        if (!profiler->checkForLaunch(&error)) {
            return tr("Couldn't start %1: %2").arg(profiler->name(), error);
        }
    }

    if (remember.toBool() && pinnedAccount) {
        if (const auto error = m_accounts.select(*pinnedAccount); !error.isEmpty()) {
            return error;
        }
    }

    m_controller = new LaunchController;
    m_controller->setParent(this);
    m_controller->setInstance(m_instance);
    m_controller->setProfiler(profiler.get());
    m_profiled = profiler != nullptr;
    connect(m_controller, &LaunchController::waitingForProfiler, this, [this](const QString& name, const QString& message) {
        m_promptId = QUuid::createUuid().toString(QUuid::WithoutBraces);
        emit launchEvent({
            { "type", "profiler_wait" },
            { "promptId", m_promptId },
            { "name", name },
            { "message", message },
        });
    });
    m_controller->setHeadlessAccount(account, owner, pinnedAccount.has_value());
    m_controller->setLaunchMode(mode);
    m_controller->setOfflineName(launchName);
    m_controller->setLaunchOptions(std::move(options));
    m_controller->setTargetToJoin(std::move(quickPlay));
    connect(m_controller, &LaunchController::launchTaskCreated, this, &LaunchSession::observeLaunch);
    connect(m_controller, &Task::status, this, [this](const QString& status) {
        emit launchEvent({ { "type", "progress" }, { "message", status }, { "current", 0 }, { "total", -1 } });
    });
    connect(m_controller, &LaunchController::headlessAccountRecovery, this, [this](const QString& accountId) {
        if (accountId.isEmpty()) {
            m_accountRecovery = { { "action", "signIn" } };
        } else {
            m_accountRecovery = { { "action", "reauthenticate" }, { "accountId", accountId } };
        }
    });
    connect(m_controller, &Task::finished, this, [this] { finish(m_controller->failReason()); });

    // Let the caller register the request and send its acknowledgement before any events.
    QMetaObject::invokeMethod(
        this,
        [this] {
            if (m_finished) {
                return;
            }
            if (!m_instance || !m_instance->canLaunch()) {
                finish(tr("The requested Minecraft instance is unavailable or already running."));
                return;
            }
            m_controller->start();
        },
        Qt::QueuedConnection);
    return {};
}

void LaunchSession::frontendDisconnected()
{
    if (m_reportedStarted && m_launch && m_launch->pid() > 0 && m_options.contains("agentPath")) {
        // The native agent observes the frontend's exit and asks Minecraft to
        // close normally so it can save. Bound the wait for a stalled JVM.
        QTimer::singleShot(20000, this, [this] { cancel(); });
    } else {
        cancel();
    }
}

bool LaunchSession::cancel()
{
    if (!m_controller || m_finished) {
        return false;
    }
    if (m_controller->getState() == Task::State::Inactive) {
        finish(tr("Aborted"));
        return true;
    }
    return m_controller->abort();
}

bool LaunchSession::respond(const QString& promptId, const QJsonValue& response)
{
    const auto choice = response.toString();
    if (m_promptId.isEmpty() || promptId != m_promptId) {
        return false;
    }
    if (!m_promptReply) {
        if (choice == "cancel") {
            return cancel();
        }
        if ((choice != "continue" && choice != "continue_without_profiler") ||
            !m_controller->proceedWithProfiler(choice == "continue_without_profiler")) {
            return false;
        }
        m_promptId.clear();
        reportStarted(m_launch->pid());
        return true;
    }
    if (choice != "continue" && choice != "cancel") {
        return false;
    }
    if (choice == "cancel") {
        return cancel();
    }
    const auto reply = std::exchange(m_promptReply, {});
    m_promptId.clear();
    reply(true);
    return true;
}

void LaunchSession::observeLaunch(LaunchTask* launch)
{
    m_launch = launch;
    connect(launch, &LaunchTask::processStarted, this, [this] {
        m_processStarted = true;
        m_progressTimer.stop();
        m_subtasks.clear();
    });
    launch->setConfirmationHandler(
        [session = QPointer(this)](const QString& title, const QString& message, std::function<void(bool)> reply) {
            if (session) {
                session->requestConfirmation(title, message, std::move(reply));
            } else {
                reply(false);
            }
        });
    connect(launch, &LaunchTask::stepStarted, this, [this](Task* step) {
        m_step = step;
        observeStep(step);
    });
    connect(launch, &LaunchTask::processStarted, this, [this](qint64 pid) {
        if (!m_profiled) {
            reportStarted(pid);
        }
    });
    connect(launch, &LaunchTask::logMessage, this, [this, launch](const QString& line, MessageLevel level) {
        emit launchEvent({ { "type", "log" }, { "message", launch->censorPrivateInfo(line) }, { "level", level.toString() } });
    });
    reportProgress();
}

void LaunchSession::reportStarted(qint64 pid)
{
    m_reportedStarted = true;
    emit launchEvent({
        { "type", "started" },
        { "pid", pid },
        { "hideLauncher", m_instance->settings()->get("CloseAfterLaunch").toBool() },
        { "quitAfterGameStop", m_instance->settings()->get("QuitAfterGameStop").toBool() },
    });
}

void LaunchSession::observeStep(Task* step)
{
    m_currentStep = step;
    m_subtasks.clear();
    m_stepProgress.reset();
    if (m_processStarted) {
        return;
    }
    const auto scheduleProgress = [this, step] {
        if (m_currentStep == step && !m_finished && !m_processStarted && !m_progressTimer.isActive()) {
            m_progressTimer.start();
        }
    };
    connect(step, &Task::status, this, scheduleProgress);
    connect(step, &Task::details, this, scheduleProgress);
    connect(step, &Task::progress, this, [this, step, scheduleProgress](qint64 current, qint64 total) {
        if (m_currentStep == step) {
            m_stepProgress.emplace(current, total);
            scheduleProgress();
        }
    });
    connect(step, &Task::stepProgress, this, [this, step, scheduleProgress](const TaskStepProgress& progress) {
        if (m_currentStep != step || m_finished || m_processStarted) {
            return;
        }
        const auto row = std::ranges::find(m_subtasks, progress.uid, &TaskStepProgress::uid);
        if (progress.isDone()) {
            if (row != m_subtasks.end()) {
                m_subtasks.erase(row);
            }
        } else if (row != m_subtasks.end()) {
            *row = progress;
        } else {
            m_subtasks.append(progress);
        }
        scheduleProgress();
    });
    scheduleProgress();
}

QString LaunchSession::progressText(QString text) const
{
    // Request status may contain a private URL. The launch pane only needs the
    // artifact name. Keep credentials, query parameters and directories out.
    static const QRegularExpression s_urlPattern(QStringLiteral(R"((?:https?|file)://[^\r\n]+)"));
    const auto url = s_urlPattern.match(text);
    if (url.hasMatch()) {
        const auto file = QUrl(url.captured()).fileName(QUrl::FullyEncoded);
        text.replace(url.capturedStart(), url.capturedLength(), file.isEmpty() ? tr("download") : file);
    }
    return m_launch->censorPrivateInfo(text);
}

void LaunchSession::reportProgress()
{
    if (!m_launch || m_finished || m_processStarted) {
        return;
    }
    QJsonArray subtasks;
    for (const auto& task : std::as_const(m_subtasks)) {
        subtasks.append(QJsonObject{
            { "id", task.uid.toString(QUuid::WithoutBraces) },
            { "message", task.status.isEmpty() ? tr("Working…") : progressText(task.status) },
            { "details", progressText(task.details) },
            { "current", task.current },
            { "total", task.total },
        });
    }
    const auto status = m_currentStep ? m_currentStep->getStatus() : QString();
    const auto [current, total] = m_stepProgress.value_or(std::pair<qint64, qint64>{ 0, -1 });
    QJsonObject progress{
        { "type", "progress" },
        { "message", status.isEmpty() ? tr("Preparing Minecraft") : progressText(status) },
        { "details", m_currentStep ? progressText(m_currentStep->getDetails()) : QString() },
        { "current", current },
        { "total", total },
        { "subtasks", subtasks },
    };
    if (progress != m_lastProgress) {
        m_lastProgress = std::move(progress);
        emit launchEvent(m_lastProgress);
    }
}

void LaunchSession::requestConfirmation(const QString& title, const QString& message, std::function<void(bool)> reply)
{
    m_promptId = QUuid::createUuid().toString(QUuid::WithoutBraces);
    m_promptReply = std::move(reply);
    emit launchEvent({
        { "type", "prompt" },
        { "promptId", m_promptId },
        { "title", m_launch->censorPrivateInfo(title) },
        { "message", m_launch->censorPrivateInfo(message) },
        { "choices", QJsonArray{ "continue", "cancel" } },
    });
}

void LaunchSession::finish(const QString& error)
{
    if (m_finished) {
        return;
    }
    m_finished = true;
    m_progressTimer.stop();
    m_promptReply = {};
    m_promptId.clear();
    const int exitCode = m_launch ? m_launch->processExitCode() : -1;
    QJsonObject payload{ { "type", "exited" }, { "exitCode", exitCode } };
    QJsonArray failures;
    if (m_launch && m_launch->getState() == Task::State::Failed && m_step && m_step->getState() == Task::State::Failed) {
        for (const auto& failure : m_step->downloadFailures()) {
            failures.append(QJsonObject{
                { "file", m_launch->censorPrivateInfo(failure.file) },
                { "url", m_launch->censorPrivateInfo(failure.url) },
                { "reason", m_launch->censorPrivateInfo(failure.reason) },
            });
        }
    }
    if (!failures.isEmpty()) {
        payload.insert("downloadFailures", failures);
        payload.insert("error", tr("Minecraft could not download all required files."));
    } else if (!error.isEmpty()) {
        payload.insert("error", error);
    }
    if (!m_accountRecovery.isEmpty()) {
        payload.insert("accountRecovery", m_accountRecovery);
    }
    emit launchEvent(payload);
    emit finished();
}

}  // namespace Sheep

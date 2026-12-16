// SPDX-License-Identifier: GPL-3.0-only

#include "Accounts.h"

#include <QBuffer>
#include <QFile>
#include <QImageReader>
#include <QJsonArray>
#include <QJsonDocument>
#include <QNetworkAccessManager>
#include <QNetworkReply>
#include <QNetworkRequest>
#include <QRegularExpression>
#include <QUuid>

#include <sys/stat.h>
#include <unistd.h>
#include <cerrno>

#include "Application.h"
#ifdef SHEEP_MSA_APP_NAME
#include "BuildConfig.h"
#endif
#include "minecraft/auth/AccountList.h"
#include "minecraft/skins/SkinList.h"
#include "minecraft/skins/SkinRequests.h"

namespace {
enum class StoreState : quint8 { Missing, PrivateFile, Unsafe };

StoreState storeState(const QString& path)
{
    struct stat info = {};
    if (::lstat(QFile::encodeName(path).constData(), &info) != 0) {
        return errno == ENOENT ? StoreState::Missing : StoreState::Unsafe;
    }
    if (S_ISREG(info.st_mode) && info.st_uid == ::geteuid() && ((info.st_mode & 0077U) == 0) && info.st_nlink == 1) {
        return StoreState::PrivateFile;
    }
    return StoreState::Unsafe;
}

QString accountId(const MinecraftAccountPtr& account)
{
    return account ? account->profileId().toLower() : QString();
}

bool validProfile(const MinecraftAccountPtr& account)
{
    static const QRegularExpression s_id("\\A[0-9a-fA-F]{32}\\z");
    static const QRegularExpression s_name("\\A[A-Za-z0-9_]{1,16}\\z");
    if (account->accountType() == AccountType::Offline) {
        const auto username = account->accountData()->minecraftProfile.name;
        return Sheep::Accounts::validOfflineName(username) &&
               account->profileId() == MinecraftAccount::uuidFromUsername(username).toString(QUuid::Id128) && account->accessToken() == "0";
    }
    return s_id.match(account->profileId()).hasMatch() && account->profileId() != QString(32, '0') &&
           s_name.match(account->accountData()->minecraftProfile.name).hasMatch();
}

bool validAuth(const MinecraftAccountPtr& account)
{
    const auto* data = account->accountData();
    return account->accountType() == AccountType::MSA && validProfile(account) && data->minecraftProfile.validity == Validity::Certain &&
           data->minecraftEntitlement.validity == Validity::Certain && !data->msaToken.refresh_token.isEmpty() &&
           !data->accessToken().isEmpty();
}

bool validDeviceChallenge(const QString& url, const QString& code, int expiresIn)
{
    static const QSet<QString> s_urls{
        "https://www.microsoft.com/link",
        "https://microsoft.com/link",
        "https://www.microsoft.com/devicelogin",
        "https://microsoft.com/devicelogin",
    };
    static const QRegularExpression s_userCode("\\A[A-Za-z0-9-]{1,32}\\z");
    return s_urls.contains(url) && s_userCode.match(code).hasMatch() && expiresIn > 0 && expiresIn <= 3600;
}

constexpr auto g_saveError =
    "Could not save accounts.json in the SheepLauncher data directory. Check its permissions and available disk space.";

QString accountStatus(const MinecraftAccountPtr& account, const QString& clientId)
{
    if (account->accountType() == AccountType::Offline) {
        return "Offline profile";
    }
    if (clientId.trimmed().isEmpty()) {
        return "Sign In Unavailable";
    }
    if (account->isActive()) {
        return "Refreshing";
    }
    const auto* data = account->accountData();
    if (data->accountState == AccountState::Expired || data->accountState == AccountState::Gone || data->msaToken.refresh_token.isEmpty()) {
        return "Expired";
    }
    if (data->accountState == AccountState::Disabled || data->msaClientID != clientId) {
        return "Sign In Required";
    }
    if (data->accountState == AccountState::Offline) {
        return "Offline";
    }
    if (data->accountState == AccountState::Errored) {
        return "Refresh Failed";
    }
    return "Signed In";
}

QJsonArray accountCapes(const MinecraftProfile& profile)
{
    QJsonArray capes;
    for (const auto& cape : profile.capes) {
        if (!cape.id.isEmpty() && cape.id.size() <= 64 && cape.alias.size() <= 128) {
            capes.append(QJsonObject{
                { "id", cape.id },
                { "name", cape.alias },
                { "active", cape.id == profile.currentCape },
            });
        }
        if (capes.size() >= 256) {
            break;
        }
    }
    return capes;
}

constexpr qsizetype g_maxTextureBytes = qsizetype{ 256 } * 1024;

QSize boundedPngSize(const QByteArray& data, int maxDimension)
{
    if (data.size() > g_maxTextureBytes || !data.startsWith("\x89PNG\r\n\x1a\n")) {
        return {};
    }
    QBuffer buffer;
    buffer.setData(data);
    buffer.open(QIODevice::ReadOnly);
    const QImageReader reader(&buffer, "png");
    const auto size = reader.size();
    return size.width() <= maxDimension && size.height() <= maxDimension ? size : QSize();
}

void appendSkin(QJsonObject& entry, const MinecraftAccountPtr& account, qsizetype& budget)
{
    const auto& data = account->accountData()->minecraftProfile.skin.data;
    constexpr qsizetype skinKeyBytes = sizeof(R"(,"skin":"")") - 1;
    const auto size = boundedPngSize(data, 1024);
    if (size.isEmpty() || ((data.size() + 2) / 3 * 4) + skinKeyBytes > budget) {
        return;
    }
    const auto skin = QString::fromLatin1(data.toBase64());
    entry.insert("skin", skin);
    budget -= skin.size() + skinKeyBytes;

    if (size != QSize(64, 32) && size != QSize(64, 64)) {
        return;
    }
    const auto face = account->getFace(8, 8).toImage().convertToFormat(QImage::Format_RGBA8888).rgbSwapped();
    if (face.isNull()) {
        return;
    }
    const auto pixels = QByteArrayView(face.constBits(), face.sizeInBytes()).toByteArray().toBase64();
    constexpr qsizetype faceKeyBytes = sizeof(R"(,"faceBgra":"")") - 1;
    if (pixels.size() + faceKeyBytes <= budget) {
        entry.insert("faceBgra", QString::fromLatin1(pixels));
        budget -= pixels.size() + faceKeyBytes;
    }
}

bool validCapePng(const QByteArray& data)
{
    return !boundedPngSize(data, 256).isEmpty() && !QImage::fromData(data, "png").isNull();
}

QUrl capeTextureUrl(const QString& address)
{
    static const QRegularExpression s_pattern(QStringLiteral("\\Ahttps?://textures\\.minecraft\\.net/texture/[0-9a-fA-F]{1,64}\\z"));
    if (!s_pattern.match(address).hasMatch()) {
        return {};
    }
    QUrl url(address);
    url.setScheme(QStringLiteral("https"));
    return url;
}

QString refreshError(AccountTaskState state)
{
    switch (state) {
        case AccountTaskState::STATE_DISABLED:
        case AccountTaskState::STATE_FAILED_HARD:
        case AccountTaskState::STATE_FAILED_GONE:
            return "This Microsoft account needs to be signed in again.";
        case AccountTaskState::STATE_OFFLINE:
            return "Could not reach the sign-in services. Check your connection and try again.";
        default:
            return "Could not refresh the Microsoft account. Try again or sign in again.";
    }
}
}  // namespace

namespace Sheep {
Accounts::Accounts(QString accountPath)
    : m_list(APPLICATION->accounts()), m_path(std::move(accountPath)), m_configured(!APPLICATION->getMSAClientID().trimmed().isEmpty())
{
    m_loginTimer.setSingleShot(true);
    connect(&m_loginTimer, &QTimer::timeout, this, [this] { stopLogin("Microsoft sign-in timed out. Start sign-in again."); });

    const auto state = storeState(m_path);
    if (state == StoreState::Unsafe) {
        m_storageError = "SheepLauncher requires accounts.json to be a private regular file owned by the current user.";
        return;
    }

    m_list->setListFilePath(m_path);
    if (state == StoreState::Missing) {
        return;
    }

    // AccountList::loadList may rename an unsupported file and silently skip broken rows.
    // Leave the existing store in place until the user can recover it.
    constexpr auto invalid =
        "SheepLauncher's accounts.json is invalid. Restore a valid copy or move it aside and relaunch to sign in again.";
    qsizetype expected = 0;
    bool savedDemo = false;
    if (!m_list->loadList([&expected, &savedDemo](const QJsonObject& root) {
            if (root.value("formatVersion") != 3 || !root.value("accounts").isArray()) {
                return false;
            }
            const auto marker = root.value("sheepDemoSelected");
            if (!marker.isUndefined() && !marker.isBool()) {
                return false;
            }
            savedDemo = marker.toBool();
            const auto rows = root.value("accounts").toArray();
            expected = rows.size();
            int defaults = 0;
            for (const auto& row : rows) {
                const auto object = row.toObject();
                const auto active = object.value("active");
                const auto type = object.value("type");
                if ((type != "MSA" && type != "Offline") || (!active.isUndefined() && !active.isBool()) ||
                    (active.toBool() && ++defaults > 1)) {
                    return false;
                }
            }
            return true;
        })) {
        m_storageError = invalid;
        return;
    }
    QSet<QString> ids;
    for (int i = 0; i < m_list->count(); ++i) {
        const auto account = m_list->at(i);
        if (!validProfile(account) || ids.contains(accountId(account))) {
            break;
        }
        ids.insert(accountId(account));
    }
    if (ids.size() != expected) {
        while (m_list->count() != 0) {
            m_list->removeAccount(m_list->index(m_list->count() - 1));
        }
        m_storageError = invalid;
        return;
    }
    m_demo = savedDemo && !m_list->defaultAccount();
    for (int i = 0; i < m_list->count(); ++i) {
        watch(m_list->at(i));
    }
}

Accounts::~Accounts()
{
    disconnectFrontend();
}

int Accounts::find(const QString& id) const
{
    for (int i = 0; i < m_list->count(); ++i) {
        if (accountId(m_list->at(i)) == id) {
            return i;
        }
    }
    return -1;
}

const Cape* Accounts::findCape(const QString& accountId, const QString& capeId) const
{
    const auto index = find(accountId);
    if (index < 0 || m_list->at(index)->accountType() != AccountType::MSA) {
        return nullptr;
    }
    const auto& capes = m_list->at(index)->accountData()->minecraftProfile.capes;
    const auto cape = capes.constFind(capeId);
    return cape == capes.cend() ? nullptr : &cape.value();
}

bool Accounts::demoSelected() const
{
    return m_demo && !m_list->defaultAccount();
}

bool Accounts::canChooseForLaunch(const MinecraftAccountPtr& account) const
{
    if (!account || !m_configured || !validProfile(account)) {
        return false;
    }
    if (account->accountType() == AccountType::Offline) {
        return static_cast<bool>(offlineOwner());
    }
    if (!account->ownsMinecraft()) {
        return false;
    }
    const auto clientId = APPLICATION->getMSAClientID();
    const auto* data = account->accountData();
    if (data->msaClientID != clientId || data->msaToken.refresh_token.isEmpty()) {
        return false;
    }
    const auto state = data->accountState;
    return state != AccountState::Disabled && state != AccountState::Expired && state != AccountState::Gone;
}

MinecraftAccountPtr Accounts::offlineOwner(bool allowReauthentication) const
{
    const auto findOwner = [this](const auto& eligible) -> MinecraftAccountPtr {
        if (const auto preferred = m_list->defaultAccount(); eligible(preferred)) {
            return preferred;
        }
        for (int row = 0; row < m_list->count(); ++row) {
            if (const auto account = m_list->at(row); eligible(account)) {
                return account;
            }
        }
        return nullptr;
    };
    auto owner = findOwner([this](const MinecraftAccountPtr& account) {
        return account && account->accountType() == AccountType::MSA && canChooseForLaunch(account);
    });
    if (owner || !allowReauthentication) {
        return owner;
    }
    return findOwner([](const MinecraftAccountPtr& account) {
        return account && account->accountType() == AccountType::MSA && validProfile(account) && account->ownsMinecraft();
    });
}

bool Accounts::validOfflineName(const QString& name)
{
    static const QRegularExpression s_pattern(QStringLiteral("\\A[A-Za-z0-9_]{3,16}\\z"));
    return s_pattern.match(name).hasMatch();
}

QString Accounts::addOffline(const QString& name)
{
    if (!validOfflineName(name)) {
        return "Use 3–16 letters, numbers or underscores for the offline name.";
    }
    if (!m_list->anyAccountIsValid() || !offlineOwner()) {
        return "Sign in with a Microsoft account that owns Minecraft: Java Edition first.";
    }

    const auto account = MinecraftAccount::createOffline(name);
    if (!account || !validProfile(account)) {
        return "Could not create the offline profile.";
    }
    if (find(accountId(account)) >= 0) {
        return "An offline profile with this name already exists.";
    }
    const auto login = account->login();
    login->start();
    if (!login->wasSuccessful()) {
        return "Could not initialize the offline profile.";
    }

    m_list->addAccount(account);
    if (!save()) {
        m_list->removeAccount(m_list->index(m_list->count() - 1));
        return g_saveError;
    }
    return {};
}

QJsonObject Accounts::snapshot() const
{
    QJsonArray accounts;
    QList<MinecraftAccountPtr> visibleAccounts;
    const auto clientId = APPLICATION->getMSAClientID();
    for (int i = 0; i < m_list->count(); ++i) {
        const auto account = m_list->at(i);
        if (!validProfile(account)) {
            continue;
        }
        visibleAccounts.append(account);
        accounts.append(QJsonObject{
            { "id", accountId(account) },
            { "name", account->profileName() },
            { "ownsMinecraft", account->ownsMinecraft() },
            { "status", accountStatus(account, clientId) },
            { "offline", account->accountType() == AccountType::Offline },
            { "launchEligible", canChooseForLaunch(account) },
            { "capes", QJsonArray() },
        });
    }
    // Keep appearance data within the frontend's 16 MiB packet limit. Leave
    // space for the RPC envelope, login state, and the protocol newline.
    constexpr qsizetype maxAccountsBytes = (16 * 1024 * 1024) - (8 * 1024);
    auto appearanceBudget = maxAccountsBytes - QJsonDocument(accounts).toJson(QJsonDocument::Compact).size();
    for (qsizetype i = 0; i < accounts.size() && appearanceBudget > 0; ++i) {
        auto entry = accounts.at(i).toObject();
        const auto& profile = visibleAccounts.at(i)->accountData()->minecraftProfile;
        const auto capes = accountCapes(profile);
        const auto capeBytes = QJsonDocument(capes).toJson(QJsonDocument::Compact).size() - 2;
        if (capeBytes <= appearanceBudget) {
            appearanceBudget -= capeBytes;
            entry.insert("capes", capes);
        }
        const auto variant = profile.skin.variant.toUpper();
        constexpr qsizetype variantBytes = 24;
        if ((variant == "CLASSIC" || variant == "SLIM") && variantBytes <= appearanceBudget) {
            appearanceBudget -= variantBytes;
            entry.insert("skinVariant", variant);
        }
        appendSkin(entry, visibleAccounts.at(i), appearanceBudget);
        accounts.replace(i, entry);
    }
    auto state = m_loginState;
    if (state.contains("userCode")) {
        const auto remaining = m_codeLifetime - (m_codeTimer.elapsed() / 1000);
        state.insert("expiresIn", static_cast<int>(qMax<qint64>(remaining, 0)));
    }
    QJsonObject result{
        { "configured", m_configured },
        { "accounts", accounts },
        { "activeId", accountId(m_list->defaultAccount()) },
        { "demoSelected", demoSelected() },
        { "login", state.isEmpty() ? QJsonValue(QJsonValue::Null) : QJsonValue(state) },
    };
#ifdef SHEEP_MSA_APP_NAME
    if (m_configured && APPLICATION->getMSAClientID() == BuildConfig.MSA_CLIENT_ID) {
        result.insert("provider", QStringLiteral(SHEEP_MSA_APP_NAME));
    }
#endif
    return result;
}

QString Accounts::login(const QString& id, const QString& accountId, bool useDeviceCode)
{
    if (!m_configured) {
        return "Microsoft sign-in is unavailable. Configure SheepLauncher with a Microsoft application client ID.";
    }
    if (m_task) {
        return "A Microsoft sign-in is already in progress.";
    }
    if (m_usedLoginIds.contains(id)) {
        return "Use a new login ID for each sign-in attempt.";
    }
    if (!accountId.isEmpty()) {
        const auto index = find(accountId);
        if (index < 0 || m_list->at(index)->accountType() != AccountType::MSA) {
            return "Choose the saved Microsoft account to sign in again.";
        }
        m_reauthAccount = m_list->at(index);
    }

    m_usedLoginIds.insert(id);
    m_loginState = { { "id", id },
                     { "state", "pending" },
                     { "status", useDeviceCode ? "Requesting a sign-in code from Microsoft…" : "Preparing Microsoft browser sign-in…" } };
    m_candidate = MinecraftAccount::createBlankMSA();
    m_task = m_candidate->login(useDeviceCode);
    connect(m_task.get(), &AuthFlow::authorizeWithBrowser, this, [this](const QUrl& url) {
        if (!url.isValid() || url.scheme() != "https" || url.host() != "login.microsoftonline.com" || url.port(443) != 443 ||
            !url.userInfo().isEmpty() || url.path() != "/consumers/oauth2/v2.0/authorize") {
            QTimer::singleShot(0, this, [this, currentId = m_loginState.value("id")] {
                if (m_task && m_loginState.value("id") == currentId) {
                    stopLogin("Microsoft returned an invalid sign-in link. Start sign-in again.");
                }
            });
            return;
        }
        m_loginState.insert("browserUrl", url.toString(QUrl::FullyEncoded));
        m_loginState.insert("status", "Finish signing in in your browser.");
        m_loginTimer.start(600000);
    });
    connect(m_task.get(), &AuthFlow::authorizeWithBrowserWithExtra, this, [this](const QString& url, const QString& code, int expiresIn) {
        if (!validDeviceChallenge(url, code, expiresIn)) {
            // Let the current auth-step callback unwind before stopping its timers.
            QTimer::singleShot(0, this, [this, currentId = m_loginState.value("id")] {
                if (m_task && m_loginState.value("id") == currentId) {
                    stopLogin("Microsoft returned an invalid sign-in code. Start sign-in again.");
                }
            });
            return;
        }
        m_codeLifetime = expiresIn;
        m_codeTimer.start();
        m_loginTimer.start((expiresIn + 60) * 1000);
        m_loginState.insert("status", "Enter the code on Microsoft's sign-in page.");
        m_loginState.insert("url", url);
        m_loginState.insert("userCode", code);
    });
    connect(m_task.get(), &Task::status, this, [this](const QString&) {
        if (m_loginState.contains("userCode") || m_loginState.contains("browserUrl")) {
            m_loginState.remove("url");
            m_loginState.remove("userCode");
            m_loginState.remove("browserUrl");
            m_loginState.insert("status", "Checking your Minecraft account…");
            m_loginTimer.start(120000);
        }
    });
    connect(m_task.get(), &Task::succeeded, this, &Accounts::saveLogin);
    connect(m_task.get(), &Task::failed, this, [this](const QString&) {
        if (m_codeTimer.isValid() && m_codeTimer.elapsed() >= static_cast<qint64>(m_codeLifetime) * 1000) {
            finishLogin(false, "The Microsoft sign-in code expired. Start sign-in again.");
        } else if (m_task->taskState() == AccountTaskState::STATE_OFFLINE) {
            finishLogin(false, "Could not reach a sign-in service. Check your connection and try again.");
        } else {
            finishLogin(false, "Microsoft sign-in failed. Start sign-in again and check your Microsoft and Xbox account setup.");
        }
    });
    connect(m_task.get(), &Task::aborted, this, [this] { finishLogin(false, "Microsoft sign-in was cancelled."); });
    m_loginTimer.start(120000);
    m_task->start();
    return {};
}

QString Accounts::cancel(const QString& id)
{
    if (m_loginState.value("id") != id) {
        return "Unknown login ID.";
    }
    if (m_task) {
        stopLogin("Microsoft sign-in was cancelled.");
    }
    return {};
}

void Accounts::disconnectFrontend()
{
    m_refreshReplies.clear();
    for (const auto& request : std::as_const(m_skinChanges)) {
        request->disconnect(this);
        request->abort();
    }
    m_skinChanges.clear();
    const auto downloads = m_capeDownloads.keys();
    m_capeDownloads.clear();
    for (auto* download : downloads) {
        download->disconnect(this);
        download->abort();
        download->deleteLater();
    }
    if (m_task) {
        stopLogin("Microsoft sign-in was cancelled.");
    }
}

void Accounts::stopLogin(const QString& status)
{
    m_task->disconnect(this);
    if (m_task->isRunning()) {
        m_task->abort();
    }
    finishLogin(false, status);
}

void Accounts::finishLogin(bool succeeded, const QString& status)
{
    m_loginTimer.stop();
    m_codeTimer.invalidate();
    m_loginState = { { "id", m_loginState.value("id") }, { "state", succeeded ? "success" : "failed" }, { "status", status } };
    m_task.reset();
    m_candidate.reset();
    m_reauthAccount.reset();
}

void Accounts::saveLogin()
{
    if (!m_candidate->hasProfile()) {
        finishLogin(false, "This Microsoft account has no Minecraft Java profile. Set up your profile, then sign in again.");
        return;
    }
    if (!validAuth(m_candidate)) {
        finishLogin(false, "Microsoft returned invalid Minecraft account data. Start sign-in again.");
        return;
    }

    const auto index = find(accountId(m_candidate));
    const auto previous = index < 0 ? MinecraftAccountPtr() : m_list->at(index);
    if (m_reauthAccount && previous != m_reauthAccount) {
        finishLogin(false, "Sign in with the Microsoft account for the selected Minecraft profile.");
        return;
    }
    if (previous && (previous->isActive() || previous->isInUse() || m_skinChanges.contains(accountId(previous)))) {
        finishLogin(false, "Wait for the account refresh or game to finish, then sign in again.");
        return;
    }

    const auto previousDefault = m_list->defaultAccount();
    const bool previousDemo = m_demo;
    // AccountList replaces an existing account by exact profile ID. Canonicalize after matching our stable ID.
    if (previous) {
        m_candidate->accountData()->minecraftProfile.id = previous->profileId();
    }
    m_list->addAccount(m_candidate);
    if (!m_reauthAccount) {
        m_list->setDefaultAccount(m_candidate);
        m_demo = false;
    }
    if (!save()) {
        if (previous) {
            m_list->addAccount(previous);
        } else {
            m_list->removeAccount(m_list->index(m_list->count() - 1));
        }
        m_list->setDefaultAccount(previousDefault);
        m_demo = previousDemo;
        finishLogin(false, g_saveError);
        return;
    }
    if (previous) {
        previous->disconnect(this);
    }
    watch(m_candidate);
    finishLogin(true, m_candidate->ownsMinecraft() ? "Microsoft account signed in."
                                                   : "Microsoft account signed in. Minecraft Java Edition ownership was not found.");
}

QString Accounts::select(const QString& id, bool selectDemo)
{
    MinecraftAccountPtr account;
    if (!id.isEmpty()) {
        const auto index = find(id);
        if (index < 0) {
            return "Unknown account ID.";
        }
        account = m_list->at(index);
        if (account->accountType() == AccountType::Offline && !offlineOwner()) {
            return "Sign in with a Microsoft account that owns Minecraft: Java Edition first.";
        }
    }
    const auto previous = m_list->defaultAccount();
    const bool previousDemo = m_demo;
    const bool nextDemo = !account && selectDemo;
    if (account == previous && nextDemo == previousDemo) {
        return {};
    }
    m_list->setDefaultAccount(account);
    m_demo = nextDemo;
    if (!save()) {
        m_list->setDefaultAccount(previous);
        m_demo = previousDemo;
        return g_saveError;
    }
    return {};
}

QString Accounts::move(const QString& id, const QString& targetId)
{
    const auto from = find(id);
    const auto to = find(targetId);
    if (from < 0 || to < 0) {
        return "Unknown account ID.";
    }
    if (from == to) {
        return {};
    }

    const auto account = m_list->at(from);
    m_list->moveAccount(m_list->index(from), to - from);
    if (m_list->at(to) != account) {
        return "Could not reorder accounts.";
    }
    if (!save()) {
        m_list->moveAccount(m_list->index(to), from - to);
        return g_saveError;
    }
    return {};
}

QString Accounts::remove(const QString& id)
{
    const auto index = find(id);
    if (index < 0) {
        return "Unknown account ID.";
    }
    const auto account = m_list->at(index);
    if (account->isActive() || account->isInUse() || m_skinChanges.contains(id)) {
        return "Wait for the account operation or game to finish before removing this account.";
    }

    const auto previousDefault = m_list->defaultAccount();
    m_list->removeAccount(m_list->index(index));
    if (!save()) {
        m_list->addAccount(account);
        m_list->moveAccount(m_list->index(m_list->count() - 1), index - m_list->count() + 1);
        m_list->setDefaultAccount(previousDefault);
        return g_saveError;
    }
    account->disconnect(this);
    return {};
}

void Accounts::refresh(const QString& id, Reply reply)
{
    const auto index = find(id);
    if (index < 0) {
        reply({}, "Unknown account ID.");
        return;
    }
    if (!m_configured) {
        reply({}, "Microsoft sign-in is unavailable. Configure SheepLauncher with a Microsoft application client ID.");
        return;
    }

    const auto account = m_list->at(index);
    if (account->accountType() == AccountType::Offline) {
        reply({}, "Offline profiles cannot be refreshed.");
        return;
    }
    auto refreshTask = account->currentTask();
    if (!refreshTask) {
        if (account->isInUse()) {
            reply({}, "Close the games using this Microsoft account before refreshing it.");
            return;
        }
        const auto* data = account->accountData();
        if (data->msaClientID != APPLICATION->getMSAClientID() || data->msaToken.refresh_token.isEmpty() ||
            data->accountState == AccountState::Disabled || data->accountState == AccountState::Expired ||
            data->accountState == AccountState::Gone) {
            reply({}, "This Microsoft account needs to be signed in again.");
            return;
        }
        refreshTask = account->refresh();
    }

    auto* flow = refreshTask.get();
    if (m_refreshReplies.contains(flow)) {
        m_refreshReplies[flow].append(std::move(reply));
        return;
    }
    m_refreshReplies.insert(flow, { std::move(reply) });
    connect(flow, &Task::finished, this, [this, flow, id] {
        // The shared refresh may finish after the frontend disconnects.
        const auto replies = m_refreshReplies.take(flow);
        if (replies.isEmpty()) {
            return;
        }
        if (!flow->wasSuccessful() || m_unsavedRefreshes.contains(id)) {
            const auto error = flow->wasSuccessful() ? QString(g_saveError) : refreshError(flow->taskState());
            for (const auto& reply : replies) {
                reply({}, error);
            }
            return;
        }
        const auto result = snapshot();
        for (const auto& reply : replies) {
            reply(result, {});
        }
    });
    if (flow->getState() == Task::State::Inactive) {
        flow->start();
    }
}

void Accounts::changeSkin(const QJsonObject& params, bool reset, const Reply& reply)
{
    const auto id = params.value("accountId").toString();
    const auto index = find(id);
    if (index < 0 || !params.value("confirmed").toBool()) {
        reply({}, "Confirm a skin change for a saved Minecraft profile.");
        return;
    }

    const auto account = m_list->at(index);
    if (account->accountType() != AccountType::MSA || !validProfile(account) || !account->ownsMinecraft() ||
        accountStatus(account, APPLICATION->getMSAClientID()) != "Signed In") {
        reply({}, "Sign in to a Microsoft account with Minecraft Java Edition.");
        return;
    }
    if (account->isInUse() || m_skinChanges.contains(id)) {
        reply({}, "Wait for the game or skin change to finish.");
        return;
    }

    QByteArray png;
    const auto model = params.value("model").toString();
    if (!reset) {
        const auto encoded = params.value("png").toString().toLatin1();
        QBuffer source;
        source.setData(QByteArray::fromBase64(encoded, QByteArray::AbortOnBase64DecodingErrors));
        source.open(QIODevice::ReadOnly);
        png = SkinList::readSkinPng(source);
        if (png.isEmpty() || (model != "SLIM" && model != "CLASSIC")) {
            reply({}, "Select a valid Minecraft skin and model.");
            return;
        }
    }

    auto submit = [this, account, id, png, model, reset, reply](const QJsonObject&, const QString& error) {
        if (!error.isEmpty()) {
            reply({}, error);
            return;
        }
        const auto current = find(id);
        if (current < 0 || m_list->at(current) != account || !validAuth(account) || !account->ownsMinecraft() || account->isInUse() ||
            account->isActive() || m_skinChanges.contains(id)) {
            reply({}, "Account unavailable. Refresh the selected Microsoft account and try again.");
            return;
        }

        const auto request =
            reset ? makeSkinDeleteRequest(account->accessToken()) : makeSkinUploadRequest(account->accessToken(), png, model);
        request->restrictUpload();
        request->setNetwork(APPLICATION->network());
        m_skinChanges.insert(id, request);
        connect(request.get(), &Task::finished, this, [this, id, reply] {
            const auto completed = m_skinChanges.take(id);
            if (!completed->wasSuccessful()) {
                reply({}, "Minecraft could not confirm the skin change. Refresh the account before trying again.");
                return;
            }
            refresh(id, [reply](const QJsonObject& snapshot, const QString& failure) {
                if (!failure.isEmpty()) {
                    reply({}, "Skin changed, but the profile could not be refreshed. Refresh the account to see the change.");
                    return;
                }
                reply(snapshot, {});
            });
        });
        QTimer::singleShot(30000, request.get(), [pending = request.get()] {
            if (pending->isRunning()) {
                pending->abort();
            }
        });
        request->start();
    };
    if (account->shouldRefresh() || !validAuth(account)) {
        refresh(id, std::move(submit));
        return;
    }
    submit({}, {});
}

void Accounts::cape(const QString& accountId, const QString& capeId, Reply reply)
{
    constexpr auto unavailable = "The cape is unavailable for this Minecraft account.";
    const auto* ownedCape = findCape(accountId, capeId);
    if (!ownedCape) {
        reply({}, unavailable);
        return;
    }
    if (validCapePng(ownedCape->data)) {
        reply({ { "png", QString::fromLatin1(ownedCape->data.toBase64()) } }, {});
        return;
    }

    const auto url = capeTextureUrl(ownedCape->url);
    if (url.isEmpty()) {
        reply({}, unavailable);
        return;
    }
    if (const auto* cached = m_capeCache.object(url)) {
        reply({ { "png", QString::fromLatin1(*cached) } }, {});
        return;
    }
    if (m_capeDownloads.size() >= 8) {
        reply({}, "Wait for the other cape previews to finish loading and try again.");
        return;
    }

    QNetworkRequest request(url);
    request.setAttribute(QNetworkRequest::RedirectPolicyAttribute, QNetworkRequest::ManualRedirectPolicy);
    request.setAttribute(QNetworkRequest::CookieLoadControlAttribute, QNetworkRequest::Manual);
    request.setAttribute(QNetworkRequest::CookieSaveControlAttribute, QNetworkRequest::Manual);
    request.setAttribute(QNetworkRequest::AuthenticationReuseAttribute, QNetworkRequest::Manual);
    request.setAttribute(QNetworkRequest::CacheLoadControlAttribute, QNetworkRequest::AlwaysNetwork);
    request.setAttribute(QNetworkRequest::CacheSaveControlAttribute, false);
    auto* download = APPLICATION->network()->get(request);
    download->setReadBufferSize(g_maxTextureBytes + 1);
    m_capeDownloads.insert(download, QByteArray());
    connect(download, &QNetworkReply::readyRead, this, [this, download] {
        auto& data = m_capeDownloads[download];
        data.append(download->read(g_maxTextureBytes + 1 - data.size()));
        if (data.size() > g_maxTextureBytes) {
            download->abort();
        }
    });
    connect(download, &QNetworkReply::finished, this, [this, download, accountId, capeId, url, reply = std::move(reply)] {
        constexpr auto downloadError = "Could not load this cape from Minecraft's texture service.";
        download->deleteLater();
        auto data = m_capeDownloads.take(download);
        if (download->error() != QNetworkReply::NoError || download->attribute(QNetworkRequest::HttpStatusCodeAttribute).toInt() != 200 ||
            data.size() > g_maxTextureBytes) {
            reply({}, downloadError);
            return;
        }
        data.append(download->read(g_maxTextureBytes + 1 - data.size()));
        if (!validCapePng(data)) {
            reply({}, downloadError);
            return;
        }
        const auto* currentCape = findCape(accountId, capeId);
        if (!currentCape || capeTextureUrl(currentCape->url) != url) {
            reply({}, unavailable);
            return;
        }
        const auto png = data.toBase64();
        m_capeCache.insert(url, new QByteArray(png), png.size());
        reply({ { "png", QString::fromLatin1(png) } }, {});
    });
    QTimer::singleShot(15000, download, [download] {
        if (download->isRunning()) {
            download->abort();
        }
    });
}

bool Accounts::save()
{
    QJsonObject fields;
    if (demoSelected()) {
        fields.insert("sheepDemoSelected", true);
    }
    if (storeState(m_path) == StoreState::Unsafe || !m_list->saveList(false, std::move(fields))) {
        return false;
    }
    m_unsavedRefreshes.clear();
    return true;
}

void Accounts::watch(const MinecraftAccountPtr& account)
{
    connect(account.get(), &MinecraftAccount::activityChanged, this, [this, raw = account.get()](bool active) {
        if (active || raw->accountState() != AccountState::Online) {
            return;
        }
        const auto row = find(raw->profileId().toLower());
        if (row >= 0 && m_list->at(row).get() == raw && validAuth(m_list->at(row)) && !save()) {
            m_unsavedRefreshes.insert(raw->profileId().toLower());
            qWarning("Could not save refreshed SheepLauncher accounts.");
        }
    });
}
}  // namespace Sheep

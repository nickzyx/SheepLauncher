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

#include <cerrno>
#include <sys/stat.h>
#include <unistd.h>

#include "Application.h"
#include "BuildConfig.h"
#include "minecraft/auth/AccountList.h"

namespace {
enum class StoreState { Missing, PrivateFile, Unsafe };

StoreState storeState(const QString& path)
{
    struct stat info {};
    if (::lstat(QFile::encodeName(path).constData(), &info) != 0)
        return errno == ENOENT ? StoreState::Missing : StoreState::Unsafe;
    if (S_ISREG(info.st_mode) && info.st_uid == ::geteuid() && !(info.st_mode & 0077) && info.st_nlink == 1)
        return StoreState::PrivateFile;
    return StoreState::Unsafe;
}

QString accountId(const MinecraftAccountPtr& account)
{
    return account ? account->profileId().toLower() : QString();
}

bool validProfile(const MinecraftAccountPtr& account)
{
    static const QRegularExpression id("\\A[0-9a-fA-F]{32}\\z");
    static const QRegularExpression name("\\A[A-Za-z0-9_]{1,16}\\z");
    return account->accountType() == AccountType::MSA && id.match(account->profileId()).hasMatch() &&
           account->profileId() != QString(32, '0') &&
           name.match(account->accountData()->minecraftProfile.name).hasMatch();
}

bool validAuth(const MinecraftAccountPtr& account)
{
    const auto* data = account->accountData();
    return validProfile(account) && data->minecraftProfile.validity == Validity::Certain &&
           data->minecraftEntitlement.validity == Validity::Certain && !data->msaToken.refresh_token.isEmpty() &&
           !data->accessToken().isEmpty();
}

bool validDeviceChallenge(const QString& url, const QString& code, int expiresIn)
{
    static const QSet<QString> urls{ "https://www.microsoft.com/link", "https://microsoft.com/link",
                                    "https://www.microsoft.com/devicelogin", "https://microsoft.com/devicelogin" };
    static const QRegularExpression userCode("\\A[A-Za-z0-9-]{1,32}\\z");
    return urls.contains(url) && userCode.match(code).hasMatch() && expiresIn > 0 && expiresIn <= 3600;
}

constexpr auto saveError = "Could not save accounts.json in the SheepLauncher data directory. Check its permissions and available disk space.";

QString accountStatus(const MinecraftAccountPtr& account, const QString& clientId)
{
    if (clientId.trimmed().isEmpty())
        return "Sign In Unavailable";
    if (account->isActive())
        return "Refreshing";
    const auto* data = account->accountData();
    if (data->accountState == AccountState::Expired || data->accountState == AccountState::Gone || data->msaToken.refresh_token.isEmpty())
        return "Expired";
    if (data->accountState == AccountState::Disabled || data->msaClientID != clientId)
        return "Sign In Required";
    if (data->accountState == AccountState::Offline)
        return "Offline";
    if (data->accountState == AccountState::Errored)
        return "Refresh Failed";
    return "Signed In";
}

QJsonArray accountCapes(const MinecraftProfile& profile)
{
    QJsonArray capes;
    for (const auto& cape : profile.capes) {
        if (!cape.id.isEmpty() && cape.id.size() <= 64 && cape.alias.size() <= 128) {
            capes.append(QJsonObject{ { "id", cape.id }, { "name", cape.alias },
                                      { "active", cape.id == profile.currentCape } });
        }
        if (capes.size() >= 256)
            break;
    }
    return capes;
}

constexpr qsizetype maxTextureBytes = 256 * 1024;

QSize boundedPngSize(const QByteArray& data, int maxDimension)
{
    if (data.size() > maxTextureBytes || !data.startsWith("\x89PNG\r\n\x1a\n"))
        return {};
    QBuffer buffer;
    buffer.setData(data);
    buffer.open(QIODevice::ReadOnly);
    QImageReader reader(&buffer, "png");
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
    static const QRegularExpression pattern(QStringLiteral("\\Ahttps?://textures\\.minecraft\\.net/texture/[0-9a-fA-F]{1,64}\\z"));
    if (!pattern.match(address).hasMatch())
        return {};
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
Accounts::Accounts(const QString& accountPath)
    : list(APPLICATION->accounts()), path(accountPath), configured(!APPLICATION->getMSAClientID().trimmed().isEmpty())
{
    loginTimer.setSingleShot(true);
    connect(&loginTimer, &QTimer::timeout, this, [this] { stopLogin("Microsoft sign-in timed out. Start sign-in again."); });

    const auto state = storeState(path);
    if (state == StoreState::Unsafe) {
        storageError = "SheepLauncher requires accounts.json to be a private regular file owned by the current user.";
        return;
    }

    list->setListFilePath(path);
    if (state == StoreState::Missing)
        return;

    // AccountList::loadList may rename an unsupported file and silently skip broken rows.
    // Leave the existing store in place until the user can recover it.
    constexpr auto invalid = "SheepLauncher's accounts.json is invalid. Restore a valid copy or move it aside and relaunch to sign in again.";
    qsizetype expected = 0;
    bool savedDemo = false;
    if (!list->loadList([&expected, &savedDemo](const QJsonObject& root) {
            if (root.value("formatVersion") != 3 || !root.value("accounts").isArray())
                return false;
            const auto marker = root.value("sheepDemoSelected");
            if (!marker.isUndefined() && !marker.isBool())
                return false;
            savedDemo = marker.toBool();
            const auto rows = root.value("accounts").toArray();
            expected = rows.size();
            int defaults = 0;
            for (const auto& row : rows) {
                const auto object = row.toObject();
                const auto active = object.value("active");
                if (object.value("type") != "MSA" || (!active.isUndefined() && !active.isBool()) || (active.toBool() && ++defaults > 1))
                    return false;
            }
            return true;
        })) {
        storageError = invalid;
        return;
    }
    QSet<QString> ids;
    for (int i = 0; i < list->count(); ++i) {
        const auto account = list->at(i);
        if (!validProfile(account) || ids.contains(accountId(account)))
            break;
        ids.insert(accountId(account));
    }
    if (ids.size() != expected) {
        while (list->count())
            list->removeAccount(list->index(list->count() - 1));
        storageError = invalid;
        return;
    }
    demo = savedDemo && !list->defaultAccount();
    for (int i = 0; i < list->count(); ++i)
        watch(list->at(i));
}

Accounts::~Accounts()
{
    disconnectFrontend();
}

int Accounts::find(const QString& id) const
{
    for (int i = 0; i < list->count(); ++i) {
        if (accountId(list->at(i)) == id)
            return i;
    }
    return -1;
}

const Cape* Accounts::findCape(const QString& accountId, const QString& capeId) const
{
    const auto index = find(accountId);
    if (index < 0)
        return nullptr;
    const auto& capes = list->at(index)->accountData()->minecraftProfile.capes;
    const auto cape = capes.constFind(capeId);
    return cape == capes.cend() ? nullptr : &cape.value();
}

bool Accounts::demoSelected() const
{
    return demo && !list->defaultAccount();
}

bool Accounts::canChooseForLaunch(const MinecraftAccountPtr& account) const
{
    if (!account || !configured || !validProfile(account) || !account->ownsMinecraft())
        return false;
    const auto clientId = APPLICATION->getMSAClientID();
    const auto* data = account->accountData();
    if (data->msaClientID != clientId || data->msaToken.refresh_token.isEmpty())
        return false;
    const auto state = data->accountState;
    return state != AccountState::Disabled && state != AccountState::Expired && state != AccountState::Gone;
}

QJsonObject Accounts::snapshot() const
{
    QJsonArray accounts;
    QList<MinecraftAccountPtr> visibleAccounts;
    const auto clientId = APPLICATION->getMSAClientID();
    for (int i = 0; i < list->count(); ++i) {
        const auto account = list->at(i);
        if (!validProfile(account))
            continue;
        visibleAccounts.append(account);
        accounts.append(QJsonObject{ { "id", accountId(account) }, { "name", account->profileName() },
                                     { "ownsMinecraft", account->ownsMinecraft() }, { "status", accountStatus(account, clientId) },
                                     { "launchEligible", canChooseForLaunch(account) },
                                     { "capes", QJsonArray() } });
    }
    // Keep appearance data within the frontend's 16 MiB packet limit. Leave
    // space for the RPC envelope, login state, and the protocol newline.
    constexpr qsizetype maxAccountsBytes = 16 * 1024 * 1024 - 8 * 1024;
    auto appearanceBudget = maxAccountsBytes - QJsonDocument(accounts).toJson(QJsonDocument::Compact).size();
    for (qsizetype i = 0; i < accounts.size() && appearanceBudget > 0; ++i) {
        auto entry = accounts.at(i).toObject();
        const auto& profile = visibleAccounts.at(i)->accountData()->minecraftProfile;
        auto capes = accountCapes(profile);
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
    auto state = loginState;
    if (state.contains("userCode")) {
        const auto remaining = codeLifetime - codeTimer.elapsed() / 1000;
        state.insert("expiresIn", static_cast<int>(qMax<qint64>(remaining, 0)));
    }
    QJsonObject result{ { "configured", configured }, { "accounts", accounts }, { "activeId", accountId(list->defaultAccount()) },
                        { "demoSelected", demoSelected() },
                        { "login", state.isEmpty() ? QJsonValue(QJsonValue::Null) : QJsonValue(state) } };
#ifdef SHEEP_MSA_APP_NAME
    if (configured && APPLICATION->getMSAClientID() == BuildConfig.MSA_CLIENT_ID)
        result.insert("provider", QStringLiteral(SHEEP_MSA_APP_NAME));
#endif
    return result;
}

QString Accounts::login(const QString& id)
{
    if (!configured)
        return "Microsoft sign-in is unavailable. Configure SheepLauncher with a Microsoft application client ID.";
    if (task)
        return "A Microsoft sign-in is already in progress.";
    if (usedLoginIds.contains(id))
        return "Use a new login ID for each sign-in attempt.";

    usedLoginIds.insert(id);
    loginState = { { "id", id }, { "state", "pending" }, { "status", "Requesting a sign-in code from Microsoft…" } };
    candidate = MinecraftAccount::createBlankMSA();
    task = candidate->login(true);
    connect(task.get(), &AuthFlow::authorizeWithBrowserWithExtra, this, [this](const QString& url, const QString& code, int expiresIn) {
        if (!validDeviceChallenge(url, code, expiresIn)) {
            // Let the current auth-step callback unwind before stopping its timers.
            QTimer::singleShot(0, this, [this, currentId = loginState.value("id")] {
                if (task && loginState.value("id") == currentId)
                    stopLogin("Microsoft returned an invalid sign-in code. Start sign-in again.");
            });
            return;
        }
        codeLifetime = expiresIn;
        codeTimer.start();
        loginTimer.start((expiresIn + 60) * 1000);
        loginState.insert("status", "Enter the code on Microsoft's sign-in page.");
        loginState.insert("url", url);
        loginState.insert("userCode", code);
    });
    connect(task.get(), &Task::status, this, [this](const QString&) {
        if (loginState.contains("userCode")) {
            loginState.remove("url");
            loginState.remove("userCode");
            loginState.insert("status", "Checking your Minecraft account…");
            loginTimer.start(120000);
        }
    });
    connect(task.get(), &Task::succeeded, this, &Accounts::saveLogin);
    connect(task.get(), &Task::failed, this, [this](const QString&) {
        if (codeTimer.isValid() && codeTimer.elapsed() >= qint64(codeLifetime) * 1000)
            finishLogin(false, "The Microsoft sign-in code expired. Start sign-in again.");
        else if (task->taskState() == AccountTaskState::STATE_OFFLINE)
            finishLogin(false, "Could not reach a sign-in service. Check your connection and try again.");
        else
            finishLogin(false, "Microsoft sign-in failed. Start sign-in again and check your Microsoft and Xbox account setup.");
    });
    connect(task.get(), &Task::aborted, this, [this] { finishLogin(false, "Microsoft sign-in was cancelled."); });
    loginTimer.start(120000);
    task->start();
    return {};
}

QString Accounts::cancel(const QString& id)
{
    if (loginState.value("id") != id)
        return "Unknown login ID.";
    if (task)
        stopLogin("Microsoft sign-in was cancelled.");
    return {};
}

void Accounts::disconnectFrontend()
{
    refreshReplies.clear();
    const auto downloads = capeDownloads.keys();
    capeDownloads.clear();
    for (auto* download : downloads) {
        download->disconnect(this);
        download->abort();
        download->deleteLater();
    }
    if (task)
        stopLogin("Microsoft sign-in was cancelled.");
}

void Accounts::stopLogin(const QString& status)
{
    task->disconnect(this);
    if (task->isRunning())
        task->abort();
    finishLogin(false, status);
}

void Accounts::finishLogin(bool succeeded, const QString& status)
{
    loginTimer.stop();
    codeTimer.invalidate();
    loginState = { { "id", loginState.value("id") }, { "state", succeeded ? "success" : "failed" }, { "status", status } };
    task.reset();
    candidate.reset();
}

void Accounts::saveLogin()
{
    if (!candidate->hasProfile()) {
        finishLogin(false, "This Microsoft account has no Minecraft Java profile. Set up your profile, then sign in again.");
        return;
    }
    if (!validAuth(candidate)) {
        finishLogin(false, "Microsoft returned invalid Minecraft account data. Start sign-in again.");
        return;
    }

    const auto index = find(accountId(candidate));
    auto previous = index < 0 ? MinecraftAccountPtr() : list->at(index);
    if (previous && (previous->isActive() || previous->isInUse())) {
        finishLogin(false, "Wait for the account refresh or game to finish, then sign in again.");
        return;
    }

    const auto previousDefault = list->defaultAccount();
    const bool previousDemo = demo;
    // AccountList replaces an existing account by exact profile ID. Canonicalize after matching our stable ID.
    if (previous)
        candidate->accountData()->minecraftProfile.id = previous->profileId();
    list->addAccount(candidate);
    list->setDefaultAccount(candidate);
    demo = false;
    if (!save()) {
        if (previous)
            list->addAccount(previous);
        else
            list->removeAccount(list->index(list->count() - 1));
        list->setDefaultAccount(previousDefault);
        demo = previousDemo;
        finishLogin(false, saveError);
        return;
    }
    if (previous)
        previous->disconnect(this);
    watch(candidate);
    finishLogin(true, candidate->ownsMinecraft() ? "Microsoft account signed in."
                                                 : "Microsoft account signed in. Minecraft Java Edition ownership was not found.");
}

QString Accounts::select(const QString& id, bool selectDemo)
{
    MinecraftAccountPtr account;
    if (!id.isEmpty()) {
        const auto index = find(id);
        if (index < 0)
            return "Unknown account ID.";
        account = list->at(index);
    }
    const auto previous = list->defaultAccount();
    const bool previousDemo = demo;
    const bool nextDemo = !account && selectDemo;
    if (account == previous && nextDemo == previousDemo)
        return {};
    list->setDefaultAccount(account);
    demo = nextDemo;
    if (!save()) {
        list->setDefaultAccount(previous);
        demo = previousDemo;
        return saveError;
    }
    return {};
}

QString Accounts::move(const QString& id, const QString& targetId)
{
    const auto from = find(id);
    const auto to = find(targetId);
    if (from < 0 || to < 0)
        return "Unknown account ID.";
    if (from == to)
        return {};

    const auto account = list->at(from);
    list->moveAccount(list->index(from), to - from);
    if (list->at(to) != account)
        return "Could not reorder accounts.";
    if (!save()) {
        list->moveAccount(list->index(to), from - to);
        return saveError;
    }
    return {};
}

QString Accounts::remove(const QString& id)
{
    const auto index = find(id);
    if (index < 0)
        return "Unknown account ID.";
    auto account = list->at(index);
    if (account->isActive() || account->isInUse())
        return "Wait for the account refresh or game to finish before removing this account.";

    const auto previousDefault = list->defaultAccount();
    list->removeAccount(list->index(index));
    if (!save()) {
        list->addAccount(account);
        list->moveAccount(list->index(list->count() - 1), index - list->count() + 1);
        list->setDefaultAccount(previousDefault);
        return saveError;
    }
    account->disconnect(this);
    return {};
}

void Accounts::refresh(const QString& id, Reply reply)
{
    const auto index = find(id);
    if (index < 0)
        return reply({}, "Unknown account ID.");
    if (!configured)
        return reply({}, "Microsoft sign-in is unavailable. Configure SheepLauncher with a Microsoft application client ID.");

    const auto account = list->at(index);
    auto refreshTask = account->currentTask();
    if (!refreshTask) {
        if (account->isInUse())
            return reply({}, "Close the games using this Microsoft account before refreshing it.");
        const auto* data = account->accountData();
        if (data->msaClientID != APPLICATION->getMSAClientID() || data->msaToken.refresh_token.isEmpty() ||
            data->accountState == AccountState::Disabled || data->accountState == AccountState::Expired ||
            data->accountState == AccountState::Gone) {
            return reply({}, "This Microsoft account needs to be signed in again.");
        }
        refreshTask = account->refresh();
    }

    auto* flow = refreshTask.get();
    if (refreshReplies.contains(flow)) {
        refreshReplies[flow].append(std::move(reply));
        return;
    }
    refreshReplies.insert(flow, { std::move(reply) });
    connect(flow, &Task::finished, this, [this, flow, id] {
        // The shared refresh may finish after the frontend disconnects.
        const auto replies = refreshReplies.take(flow);
        if (replies.isEmpty())
            return;
        if (!flow->wasSuccessful() || unsavedRefreshes.contains(id)) {
            const auto error = flow->wasSuccessful() ? QString(saveError) : refreshError(flow->taskState());
            for (const auto& reply : replies)
                reply({}, error);
            return;
        }
        const auto result = snapshot();
        for (const auto& reply : replies)
            reply(result, {});
    });
    if (flow->getState() == Task::State::Inactive)
        flow->start();
}

void Accounts::cape(const QString& accountId, const QString& capeId, Reply reply)
{
    constexpr auto unavailable = "The cape is unavailable for this Minecraft account.";
    constexpr auto downloadError = "Could not load this cape from Minecraft's texture service.";
    const auto* ownedCape = findCape(accountId, capeId);
    if (!ownedCape)
        return reply({}, unavailable);
    if (validCapePng(ownedCape->data))
        return reply({ { "png", QString::fromLatin1(ownedCape->data.toBase64()) } }, {});

    const auto url = capeTextureUrl(ownedCape->url);
    if (url.isEmpty())
        return reply({}, unavailable);
    if (const auto* cached = capeCache.object(url))
        return reply({ { "png", QString::fromLatin1(*cached) } }, {});
    if (capeDownloads.size() >= 8)
        return reply({}, "Wait for the other cape previews to finish loading and try again.");

    QNetworkRequest request(url);
    request.setAttribute(QNetworkRequest::RedirectPolicyAttribute, QNetworkRequest::ManualRedirectPolicy);
    request.setAttribute(QNetworkRequest::CookieLoadControlAttribute, QNetworkRequest::Manual);
    request.setAttribute(QNetworkRequest::CookieSaveControlAttribute, QNetworkRequest::Manual);
    request.setAttribute(QNetworkRequest::AuthenticationReuseAttribute, QNetworkRequest::Manual);
    request.setAttribute(QNetworkRequest::CacheLoadControlAttribute, QNetworkRequest::AlwaysNetwork);
    request.setAttribute(QNetworkRequest::CacheSaveControlAttribute, false);
    auto* download = APPLICATION->network()->get(request);
    download->setReadBufferSize(maxTextureBytes + 1);
    capeDownloads.insert(download, QByteArray());
    connect(download, &QNetworkReply::readyRead, this, [this, download] {
        auto& data = capeDownloads[download];
        data.append(download->read(maxTextureBytes + 1 - data.size()));
        if (data.size() > maxTextureBytes)
            download->abort();
    });
    connect(download, &QNetworkReply::finished, this, [this, download, accountId, capeId, url, reply = std::move(reply)] {
        download->deleteLater();
        auto data = capeDownloads.take(download);
        if (download->error() != QNetworkReply::NoError || download->attribute(QNetworkRequest::HttpStatusCodeAttribute).toInt() != 200 ||
            data.size() > maxTextureBytes)
            return reply({}, downloadError);
        data.append(download->read(maxTextureBytes + 1 - data.size()));
        if (!validCapePng(data))
            return reply({}, downloadError);
        const auto* currentCape = findCape(accountId, capeId);
        if (!currentCape || capeTextureUrl(currentCape->url) != url)
            return reply({}, unavailable);
        const auto png = data.toBase64();
        capeCache.insert(url, new QByteArray(png), png.size());
        reply({ { "png", QString::fromLatin1(png) } }, {});
    });
    QTimer::singleShot(15000, download, [download] {
        if (download->isRunning())
            download->abort();
    });
}

bool Accounts::save()
{
    QJsonObject fields;
    if (demoSelected())
        fields.insert("sheepDemoSelected", true);
    if (storeState(path) == StoreState::Unsafe || !list->saveList(false, std::move(fields)))
        return false;
    unsavedRefreshes.clear();
    return true;
}

void Accounts::watch(const MinecraftAccountPtr& account)
{
    connect(account.get(), &MinecraftAccount::activityChanged, this, [this, raw = account.get()](bool active) {
        if (active || raw->accountState() != AccountState::Online)
            return;
        const auto row = find(raw->profileId().toLower());
        if (row >= 0 && list->at(row).get() == raw && validAuth(list->at(row)) && !save()) {
            unsavedRefreshes.insert(raw->profileId().toLower());
            qWarning("Could not save refreshed SheepLauncher accounts.");
        }
    });
}
}  // namespace Sheep

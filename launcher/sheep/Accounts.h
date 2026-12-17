// SPDX-License-Identifier: GPL-3.0-only

#pragma once

#include <functional>

#include <QCache>
#include <QElapsedTimer>
#include <QHash>
#include <QJsonObject>
#include <QObject>
#include <QSet>
#include <QTimer>
#include <QUrl>

#include "minecraft/auth/AccountList.h"
#include "minecraft/auth/MinecraftAccount.h"
#include "net/Request.h"

namespace Sheep {
class Accounts final : public QObject {
   public:
    using Reply = std::function<void(QJsonObject result, const QString& error)>;

    explicit Accounts(QString path);
    ~Accounts() override;

    QJsonObject snapshot() const;
    bool demoSelected() const;
    bool canChooseForLaunch(const MinecraftAccountPtr& account) const;
    static bool validOfflineName(const QString& name);
    QString loadError() const { return m_storageError; }
    MinecraftAccountPtr offlineOwner(bool allowReauthentication = false) const;
    QString addOffline(const QString& name);
    QString login(const QString& id, const QString& accountId, bool useDeviceCode);
    QString cancel(const QString& id);
    QString select(const QString& id, bool demo = false);
    QString move(const QString& id, const QString& targetId);
    QString remove(const QString& id);
    void refresh(const QString& id, Reply reply);
    void changeSkin(const QJsonObject& params, bool reset, const Reply& reply);
    void cape(const QString& accountId, const QString& capeId, Reply reply);
    void disconnectFrontend();

   private:
    int find(const QString& id) const;
    const Cape* findCape(const QString& accountId, const QString& capeId) const;
    bool save();
    void watch(const MinecraftAccountPtr& account);
    void finishLogin(bool succeeded, const QString& status);
    void stopLogin(const QString& status);
    void saveLogin();

    AccountList* const m_list;
    const QString m_path;
    const bool m_configured;
    bool m_demo = false;
    QString m_storageError;
    QHash<AuthFlow*, QList<Reply>> m_refreshReplies;
    QSet<QString> m_unsavedRefreshes;
    QHash<QString, Net::Request::Ptr> m_skinChanges;
    QCache<QUrl, QByteArray> m_capeCache{ qsizetype{ 4 } * 1024 * 1024 };
    QHash<QNetworkReply*, QByteArray> m_capeDownloads;

    QSet<QString> m_usedLoginIds;
    QJsonObject m_loginState;
    QElapsedTimer m_codeTimer;
    QTimer m_loginTimer;
    int m_codeLifetime = 0;
    MinecraftAccountPtr m_reauthAccount;
    MinecraftAccountPtr m_candidate;
    shared_qobject_ptr<AuthFlow> m_task;
};
}  // namespace Sheep

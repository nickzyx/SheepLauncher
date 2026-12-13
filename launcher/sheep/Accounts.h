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

#include "minecraft/auth/MinecraftAccount.h"

class AccountList;

namespace Sheep {
class Accounts final : public QObject {
   public:
    using Reply = std::function<void(QJsonObject result, const QString& error)>;

    explicit Accounts(const QString& path);
    ~Accounts() override;

    QJsonObject snapshot() const;
    bool demoSelected() const;
    bool canChooseForLaunch(const MinecraftAccountPtr& account) const;
    QString loadError() const { return storageError; }
    QString login(const QString& id);
    QString cancel(const QString& id);
    QString select(const QString& id, bool demo = false);
    QString move(const QString& id, const QString& targetId);
    QString remove(const QString& id);
    void refresh(const QString& id, Reply reply);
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

    AccountList* const list;
    const QString path;
    const bool configured;
    bool demo = false;
    QString storageError;
    QHash<AuthFlow*, QList<Reply>> refreshReplies;
    QSet<QString> unsavedRefreshes;
    QCache<QUrl, QByteArray> capeCache{ 4 * 1024 * 1024 };
    QHash<QNetworkReply*, QByteArray> capeDownloads;

    QSet<QString> usedLoginIds;
    QJsonObject loginState;
    QElapsedTimer codeTimer;
    QTimer loginTimer;
    int codeLifetime = 0;
    MinecraftAccountPtr candidate;
    shared_qobject_ptr<AuthFlow> task;
};
}  // namespace Sheep

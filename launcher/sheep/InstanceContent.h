// SPDX-License-Identifier: GPL-3.0-only
#pragma once

#include <QJsonObject>
#include <QList>
#include <functional>

class MinecraftInstance;
class QObject;

namespace Sheep {

QJsonObject instanceResourceTarget(const QJsonObject& params, QString& error);
QJsonObject instanceContent(MinecraftInstance* instance, const QJsonObject& params, QString& error);
QList<QPair<QString, QByteArray>> instanceUploadPayload(MinecraftInstance* instance,
                                                         const QJsonObject& params,
                                                         QString& error);
void pingInstanceServers(MinecraftInstance* instance,
                         QObject* owner,
                         std::function<void(QJsonObject, QString)> reply);

}  // namespace Sheep

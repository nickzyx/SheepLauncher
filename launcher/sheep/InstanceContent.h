// SPDX-License-Identifier: GPL-3.0-only
#pragma once

#include <QJsonObject>
#include <functional>

class MinecraftInstance;
class QObject;

namespace Sheep {

QJsonObject instanceContent(MinecraftInstance* instance, const QJsonObject& params, QString& error);
void pingInstanceServers(MinecraftInstance* instance,
                         QObject* owner,
                         std::function<void(QJsonObject, QString)> reply);

}  // namespace Sheep

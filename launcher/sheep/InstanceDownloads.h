// SPDX-License-Identifier: GPL-3.0-only

#pragma once

#include <QJsonObject>
#include <functional>

class MinecraftInstance;
class QObject;

namespace Sheep {

void instanceDownloads(MinecraftInstance* instance, const QJsonObject& params, QObject* context,
                       std::function<void(QJsonObject result, QString error)> reply);

}

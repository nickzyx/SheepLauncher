// SPDX-License-Identifier: GPL-3.0-only

#pragma once

#include <QJsonObject>
#include <functional>

#include "minecraft/MinecraftInstance.h"

class QObject;

namespace Sheep {

void instanceDownloads(MinecraftInstance* instance,
                       const QJsonObject& params,
                       QObject* context,
                       std::function<void(QJsonObject result, QString error)> reply);

}  // namespace Sheep

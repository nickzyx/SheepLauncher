// SPDX-License-Identifier: GPL-3.0-only

#pragma once

#include <QJsonObject>
#include <functional>
#include <optional>

#include "minecraft/MinecraftInstance.h"

class QObject;

namespace Sheep {

// An empty ID with the override enabled represents an unavailable pin.
std::optional<QString> instanceAccountId(MinecraftInstance& instance);
QJsonObject instanceSettings(MinecraftInstance* instance, const QJsonObject& params, QString& error);

void testInstanceJava(MinecraftInstance* instance,
                      const QJsonObject& params,
                      QObject* context,
                      std::function<void(QJsonObject result, QString error)> reply);

}  // namespace Sheep

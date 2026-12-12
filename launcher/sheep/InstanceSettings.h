// SPDX-License-Identifier: GPL-3.0-only

#pragma once

#include <QJsonObject>
#include <functional>

class MinecraftInstance;
class QObject;

namespace Sheep {

QJsonObject instanceSettings(MinecraftInstance* instance, const QJsonObject& params, QString& error);

void testInstanceJava(MinecraftInstance* instance,
                      const QJsonObject& params,
                      QObject* context,
                      std::function<void(QJsonObject result, QString error)> reply);

}

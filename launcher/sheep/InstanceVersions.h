// SPDX-License-Identifier: GPL-3.0-only
#pragma once

#include <QJsonObject>
#include <QString>
#include <functional>

class MinecraftInstance;

namespace Sheep {
QJsonObject instanceVersions(MinecraftInstance* instance, const QJsonObject& params, QString& error);
void loadInstanceVersionCatalog(MinecraftInstance* instance, const QJsonObject& params, std::function<void(QJsonObject, QString)> reply);
}

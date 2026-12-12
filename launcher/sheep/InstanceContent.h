// SPDX-License-Identifier: GPL-3.0-only
#pragma once

#include <QJsonObject>

class MinecraftInstance;

namespace Sheep {

QJsonObject instanceContent(MinecraftInstance* instance, const QJsonObject& params, QString& error);

}  // namespace Sheep

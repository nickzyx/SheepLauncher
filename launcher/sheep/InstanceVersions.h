// SPDX-License-Identifier: GPL-3.0-only
#pragma once

#include <QJsonArray>
#include <QJsonObject>
#include "BaseVersion.h"
#include <QString>
#include <functional>

class MinecraftInstance;

namespace Sheep {
QJsonArray installableLoaders();
void loadLoaderVersions(const QJsonObject& params, std::function<void(QJsonObject, QString)> reply);
BaseVersion::Ptr selectedLoaderVersion(const QString& uid, const QString& version, const QString& minecraftVersion);
bool instanceHasTrait(MinecraftInstance* instance, const QString& trait);
QJsonObject instanceVersions(MinecraftInstance* instance, const QJsonObject& params, QString& error);
void loadInstanceVersionCatalog(MinecraftInstance* instance, const QJsonObject& params, std::function<void(QJsonObject, QString)> reply);
}

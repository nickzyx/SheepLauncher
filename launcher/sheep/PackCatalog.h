// SPDX-License-Identifier: GPL-3.0-only
#pragma once

#include <QJsonObject>
#include <QObject>
#include <functional>

#include "BaseInstance.h"
#include "InstanceTask.h"

namespace Sheep {
using PackReply = std::function<void(QJsonObject, InstanceTask*, QString)>;

void modrinthFilterOptions(const QObject* context, std::function<void(QJsonObject, QString)> reply);
QString saveModrinthExclusions(const QJsonValue& values);

void atlCatalog(const QJsonObject& params, QObject* context, const PackReply& reply);
void technicCatalog(const QJsonObject& params, QObject* context, const PackReply& reply);
void ftbCatalog(const QJsonObject& params, QObject* context, PackReply reply);
void modrinthUpdates(const BaseInstance& instance, const QJsonObject& params, bool apply, QObject* context, PackReply reply);
void modrinthCatalog(const QJsonObject& params, QObject* context, PackReply reply);
}  // namespace Sheep

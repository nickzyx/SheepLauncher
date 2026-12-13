// SPDX-License-Identifier: GPL-3.0-only
#pragma once

#include <QJsonObject>
#include <QObject>
#include <functional>

class InstanceTask;

namespace Sheep {
using PackReply = std::function<void(QJsonObject, InstanceTask*, QString)>;

void atlCatalog(const QJsonObject& params, QObject* context, PackReply reply);
void technicCatalog(const QJsonObject& params, QObject* context, PackReply reply);
void ftbCatalog(const QJsonObject& params, QObject* context, PackReply reply);
void modrinthCatalog(const QJsonObject& params, QObject* context, PackReply reply);
}

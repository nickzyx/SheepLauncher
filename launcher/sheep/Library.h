// SPDX-License-Identifier: GPL-3.0-only
#pragma once

#include "RuntimeCatalog.h"

class InstanceTask;

namespace Sheep {

class Library : public QObject {
   public:
    using Reply = RuntimeCatalog::Reply;
    RuntimeCatalog catalog;
    QJsonArray instances() const;
    void create(const QJsonObject& params, bool importPack, Reply reply);
    QString edit(const QString& id, const QJsonObject& params, bool rename);

   private:
    void stage(InstanceTask* task, const QString& name, const QString& group, Reply reply);
    bool creating = false;
};

}  // namespace Sheep

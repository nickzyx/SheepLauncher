// SPDX-License-Identifier: GPL-3.0-only
#pragma once

#include <QFutureWatcher>
#include <QJsonObject>
#include <QString>

#include "InstanceTask.h"
#include "Result.h"

namespace Sheep {

class LocalInstanceImport final : public InstanceTask {
   public:
    LocalInstanceImport(QString archivePath, bool modrinth);
    bool abort() override;

   protected:
    void executeTask() override;

   private:
    void unpacked();

    QString m_archivePath;
    bool m_modrinth;
    QFutureWatcher<Result<>> m_unpack;
    Task::Ptr m_install;
};

struct InstanceExportOptions {
    bool mods = true;
    bool config = true;
    bool resourcePacks = true;
    bool shaderPacks = true;
    bool saves = false;
    bool packData = true;
    bool gameOptions = false;

    static Result<InstanceExportOptions> parse(const QJsonValue& value);
    bool includesFolder(const QString& folder) const;
};

Result<> exportInstanceArchive(int instanceDescriptor,
                               const QString& instance,
                               const QString& gameDirectory,
                               const QString& destination,
                               const QString& name,
                               const QString& icon,
                               const InstanceExportOptions& options);

}  // namespace Sheep

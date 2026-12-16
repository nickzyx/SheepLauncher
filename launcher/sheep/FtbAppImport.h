// SPDX-License-Identifier: GPL-3.0-only
#pragma once

#include <QFutureWatcher>
#include <QJsonObject>
#include <QString>

#include "InstanceTask.h"
#include "Result.h"

namespace Sheep {

QString ftbAppDirectory(const QString& path);
QJsonObject listFtbAppInstances(const QString& home, const QString& selectedDirectory);
bool canStageFtbAppImport(const QString& source, const QString& creationRoot);

struct FtbAppImportResult {
    QByteArray iconPng;
    bool skippedJvmArgs = false;
    bool unsupportedLoader = false;
};

// The caller owns staging and removes it if the import fails.
Result<FtbAppImportResult> importFtbAppInstance(const QString& source, const QString& staging, const QString& name, const QString& icon);

class LocalFtbAppImport final : public InstanceTask {
   public:
    explicit LocalFtbAppImport(QString source);
    ~LocalFtbAppImport() override;
    const QByteArray& iconPng() const { return m_iconPng; }

   protected:
    void executeTask() override;

   private:
    QString m_source;
    QByteArray m_iconPng;
    QFutureWatcher<Result<FtbAppImportResult>> m_import;
};

}  // namespace Sheep

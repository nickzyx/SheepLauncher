// SPDX-License-Identifier: GPL-3.0-only
#pragma once

#include <QFutureWatcher>
#include <QJsonObject>
#include <QSet>
#include <QString>
#include <optional>

#include "InstanceTask.h"
#include "Result.h"

namespace Sheep {

class LocalInstanceImport final : public InstanceTask {
   public:
    struct Options {
        bool modrinth = false;
        bool remote = false;
        std::optional<bool> allowBundledMods;
    };

    LocalInstanceImport(QString archivePath, Options options);
    bool abort() override;

   protected:
    void executeTask() override;

   private:
    void unpacked();

    QString m_archivePath;
    Options m_options;
    struct ImportResult {
        bool modrinth = false;
        qsizetype references = 0;
    };
    static Result<ImportResult> unpackArchive(const QString& path,
                                              const QString& staging,
                                              const QString& name,
                                              const QString& icon,
                                              Options options);
    QFutureWatcher<Result<ImportResult>> m_unpack;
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

    QString format = "instance";
    QString version = "1.0.0";
    QString author;
    bool references = false;
    std::optional<QSet<QString>> selected;

    static Result<InstanceExportOptions> parse(const QJsonValue& value);
    bool includesFolder(const QString& folder) const;
};

Result<QJsonObject> previewInstanceArchive(int instance, const QString& game, const InstanceExportOptions& options);

Result<> exportInstanceArchive(int instanceDescriptor,
                               const QString& instance,
                               const QString& gameDirectory,
                               const QString& destination,
                               const QString& name,
                               const QString& icon,
                               const InstanceExportOptions& options);

}  // namespace Sheep

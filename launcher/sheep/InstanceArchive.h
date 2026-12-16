// SPDX-License-Identifier: GPL-3.0-only
#pragma once

#include <QFutureWatcher>
#include <QJsonObject>
#include <QSet>
#include <QString>
#include <atomic>
#include <functional>
#include <memory>
#include <optional>

#include "InstanceImportTask.h"
#include "Result.h"

namespace Sheep {

class LocalInstanceImport final : public InstanceImportTask {
   public:
    struct Options {
        bool modrinth = false;
        bool remote = false;
        std::optional<bool> allowBundledMods;
        QString packwizConsent;
        QString archiveSha256;
    };

    LocalInstanceImport(QString archivePath, Options options);
    ~LocalInstanceImport() override;
    bool abort() override;

   protected:
    void executeTask() override;
    void finishTechnic() override;

   private:
    void unpacked();

    QString m_archivePath;
    Options m_options;
    struct ImportResult {
        ModpackType type = ModpackType::Unknown;
        qsizetype references = 0;
        bool omittedCommands = false;
    };
    static Result<ImportResult> unpackArchive(const QString& path,
                                              const QString& staging,
                                              const QString& name,
                                              const QString& icon,
                                              const Options& options,
                                              const std::atomic_bool& cancelled,
                                              std::function<void(int)> progress);
    QFutureWatcher<Result<ImportResult>> m_unpack;
    std::shared_ptr<std::atomic_bool> m_cancelled = std::make_shared<std::atomic_bool>(false);
    bool m_extracting = false;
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

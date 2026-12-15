#pragma once

#include <cstdint>
#include <optional>

#include <QByteArray>
#include <QCryptographicHash>
#include <QHash>
#include <QQueue>
#include <QString>
#include <QUrl>
#include <QVector>
#include <utility>

#include "BaseInstance.h"
#include "InstanceTask.h"
#include "Result.h"
#include "minecraft/ModLoaderType.h"

class Resource;

class ModrinthCreationTask final : public InstanceTask {
    Q_OBJECT
    struct File {
        QString path;

        QCryptographicHash::Algorithm hashAlgorithm;
        QByteArray hash;
        QQueue<QUrl> downloads;
        bool required = true;
    };

   public:
    struct ManifestHeader {
        QString name;
        QString versionId;
    };
    static Result<ManifestHeader> manifestHeader(const QJsonObject& index);

    ModrinthCreationTask(const QString& stagingPath,
                         bool trustedSource,
                         SettingsObject* globalSettings,
                         QWidget* parent,
                         QString id,
                         QString versionId = {},
                         QString originalInstanceId = {});
    ~ModrinthCreationTask() override;

    bool abort() override;
    void setExpectedUpdateManifest(const QByteArray& hash) { m_expectedUpdateManifest = hash; }
    void setLocalBundledModsConsent(bool confirmed)
    {
        m_bundledModsPolicy = confirmed ? BundledModsPolicy::Allow : BundledModsPolicy::RequireConfirmation;
    }

    void createInstance();
    void executeTask() override;

   private slots:
    void finishInstall();

   private:
    bool parseManifest(const QString&, std::vector<File>&, bool setInternalData = true, bool showOptionalDialog = true);

    void applyOverrides();
    void installFiles();
    void ensureMetaLoop();
    void prepareHeadlessReplacement();
    void setManagedPack(BaseInstance* instance);

    [[nodiscard]] bool checkUntrustedMods();

   private:
    QWidget* m_parent = nullptr;
    bool m_trustedSource;
    enum class BundledModsPolicy : std::uint8_t { Block, RequireConfirmation, Allow };
    BundledModsPolicy m_bundledModsPolicy = BundledModsPolicy::Block;
    QByteArray m_expectedUpdateManifest;
    QString m_manifestVersion;

    QString m_minecraftVersion;
    QList<std::pair<ModLoaderType, QString>> m_loaderVersions;
    QString m_managedId, m_managedVersionId, m_managedName;

    std::vector<File> m_files;
    std::vector<File> m_optionalFiles;
    Task::Ptr m_task;

    std::optional<BaseInstance*> m_oldInstance;
    std::unique_ptr<MinecraftInstance> m_newInstance;

    QString m_rootPath = "minecraft";

    QHash<QString, Resource*> m_resources;
};

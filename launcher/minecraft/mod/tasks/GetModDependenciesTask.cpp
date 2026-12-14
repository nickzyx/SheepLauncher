// SPDX-License-Identifier: GPL-3.0-only
/*
 *  Prism Launcher - Minecraft Launcher
 *  Copyright (c) 2023 Trial97 <alexandru.tripon97@gmail.com>
 *
 *  This program is free software: you can redistribute it and/or modify
 *  it under the terms of the GNU General Public License as published by
 *  the Free Software Foundation, version 3.
 *
 *  This program is distributed in the hope that it will be useful,
 *  but WITHOUT ANY WARRANTY; without even the implied warranty of
 *  MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 *  GNU General Public License for more details.
 *
 *  You should have received a copy of the GNU General Public License
 *  along with this program.  If not, see <https://www.gnu.org/licenses/>.
 */

#include "GetModDependenciesTask.h"

#include <QDebug>
#include <QRegularExpression>
#include <algorithm>
#include <memory>
#include <utility>
#include "QObjectPtr.h"
#include "minecraft/MinecraftInstance.h"
#include "minecraft/PackProfile.h"
#include "minecraft/mod/MetadataHandler.h"
#include "minecraft/mod/ModFolderModel.h"
#include "minecraft/mod/ResourceFolderModel.h"
#include "modplatform/ModIndex.h"
#include "modplatform/ResourceAPI.h"
#include "tasks/SequentialTask.h"

namespace {

Version mcVersion(MinecraftInstance* inst)
{
    return inst->getPackProfile()->getComponent("net.minecraft")->getVersion();
}

bool checkDependencies(const std::shared_ptr<GetModDependenciesTask::PackDependency>& sel,
                       const Version& mcVersion,
                       const QSet<ModLoaderType>& loaders)
{
    return (sel->pack->versions.isEmpty() || sel->version.mcVersion.contains(mcVersion.toString())) &&
           (loaders.isEmpty() || sel->version.loaders.isEmpty() || loaders.intersects(sel->version.loaders));
}

// super lax compare (but not fuzzy)
// convert to lowercase
// convert all speratores to whitespace
// simplify sequence of internal whitespace to a single space
// efectivly compare two strings ignoring all separators and case
bool laxCompare(const QString& fsfilename, const QString& metadataFilename, bool excludeDigits = false)
{
    // allowed character seperators
    QList<QChar> allowedSeperators = { '-', '+', '.', '_' };
    if (excludeDigits) {
        allowedSeperators.append({ '0', '1', '2', '3', '4', '5', '6', '7', '8', '9' });
    }

    // copy in lowercase
    auto fsName = fsfilename.toLower();
    auto metaName = metadataFilename.toLower();

    // replace all potential allowed seperatores with whitespace
    for (auto sep : allowedSeperators) {
        fsName = fsName.replace(sep, ' ');
        metaName = metaName.replace(sep, ' ');
    }

    // remove extraneous whitespace
    fsName = fsName.simplified();
    metaName = metaName.simplified();

    return fsName.compare(metaName) == 0;
};
}  // namespace

GetModDependenciesTask::GetModDependenciesTask(MinecraftInstance* instance,
                                               ModFolderModel* folder,
                                               QList<std::shared_ptr<PackDependency>> selected)
    : SequentialTask(tr("Get dependencies"))
    , m_selected(std::move(selected))
    , m_version(mcVersion(instance))
    , m_loaderType(instance->getPackProfile()->getSupportedModLoaders())
{
    for (auto* mod : folder->allMods()) {
        m_modsFileNames << mod->fileinfo().fileName();
        if (auto meta = mod->metadata(); meta) {
            m_mods.append(meta);
        }
    }

    for (auto* model : instance->resourceLists()) {
        if (model) {
            for (auto* mod : model->allResources()) {  // only append meta
                if (auto meta = mod->metadata(); meta) {
                    m_mods.append(meta);
                }
            }
        }
    }

    prepare();
}

GetModDependenciesTask::GetModDependenciesTask(Version version,
                                               QSet<ModLoaderType> loaders,
                                               QList<std::shared_ptr<PackDependency>> selected,
                                               VerifyCandidates verifyCandidates)
    : SequentialTask(tr("Get dependencies"))
    , m_verifyCandidates(std::move(verifyCandidates))
    , m_selected(std::move(selected))
    , m_version(std::move(version))
    , m_loaderType(std::move(loaders))
{
    for (const auto& item : m_selected) {
        m_verifiedVersions.insert(item->pack->addonId.toString(), item->version.fileId.toString());
    }
    prepare();
}

void GetModDependenciesTask::executeTask()
{
    if (!m_verificationError.isEmpty()) {
        emitFailed(m_verificationError);
        return;
    }
    SequentialTask::executeTask();
}

void GetModDependenciesTask::prepare()
{
    for (const auto& sel : m_selected) {
        if (checkDependencies(sel, m_version, m_loaderType)) {
            for (const auto& dep : getDependenciesForVersion(sel->version, sel->pack->provider)) {
                queueRequirement(dep, sel->pack->provider, 20);
            }
        }
    }
}

ModPlatform::Dependency GetModDependenciesTask::getOverride(const ModPlatform::Dependency& dep,
                                                            const ModPlatform::ResourceProvider providerName)
{
    if (auto isQuilt = m_loaderType.contains(ModLoaderType::Quilt); isQuilt || m_loaderType.contains(ModLoaderType::Fabric)) {
        auto overide = ModPlatform::getOverrideDeps();
        auto isOverrideForProvider = [dep, providerName, isQuilt](const auto& o) {
            return o.provider == providerName && dep.addonId == (isQuilt ? o.fabric : o.quilt);
        };
        auto over = std::ranges::find_if(overide, isOverrideForProvider);
        if (over != overide.cend()) {
            return { .addonId = isQuilt ? over->quilt : over->fabric, .type = dep.type, .version = "" };
        }
    }
    return dep;
}

QList<ModPlatform::Dependency> GetModDependenciesTask::getDependenciesForVersion(const ModPlatform::IndexedVersion& version,
                                                                                 const ModPlatform::ResourceProvider providerName)
{
    if (m_verifyCandidates) {
        return verifiedRequirements(version, providerName);
    }
    QList<ModPlatform::Dependency> cDependencies;
    for (auto verDep : version.dependencies) {
        if (verDep.type != ModPlatform::DependencyType::REQUIRED) {
            continue;
        }
        verDep = getOverride(verDep, providerName);
        auto isOnlyVersion = providerName == ModPlatform::ResourceProvider::MODRINTH && verDep.addonId.toString().isEmpty();
        auto isDuplicateDep = [&verDep, isOnlyVersion](const ModPlatform::Dependency& i) {
            return isOnlyVersion ? i.version == verDep.version : i.addonId == verDep.addonId;
        };
        if (std::ranges::any_of(cDependencies, isDuplicateDep)) {
            continue;  // check the current dependency list
        }

        auto isKnownDependency = [&verDep, providerName, isOnlyVersion](const std::shared_ptr<PackDependency>& i) {
            return i->pack->provider == providerName &&
                   (isOnlyVersion ? i->version.version == verDep.version : i->pack->addonId == verDep.addonId);
        };
        if (std::ranges::any_of(m_selected, isKnownDependency)) {
            continue;  // check the selected versions
        }

        auto isInstalledMod = [&verDep, providerName, isOnlyVersion](const std::shared_ptr<Metadata::ModStruct>& i) {
            return i->provider == providerName && (isOnlyVersion ? i->fileId == verDep.version : i->projectId == verDep.addonId);
        };
        if (std::ranges::any_of(m_mods, isInstalledMod)) {
            continue;  // check the existing mods
        }

        if (std::ranges::any_of(m_packDependencies, isKnownDependency)) {  // check loaded dependencies
            continue;
        }

        cDependencies.append(verDep);
    }
    return cDependencies;
}

QList<ModPlatform::Dependency> GetModDependenciesTask::verifiedRequirements(const ModPlatform::IndexedVersion& version,
                                                                               ModPlatform::ResourceProvider provider)
{
    static const QRegularExpression idPattern(QStringLiteral("\\A[A-Za-z0-9_-]{1,64}\\z"));
    QList<ModPlatform::Dependency> requirements;
    for (const auto& dependency : version.dependencies) {
        if (dependency.type != ModPlatform::DependencyType::REQUIRED) {
            continue;
        }
        const auto project = dependency.addonId.toString();
        const auto& pin = dependency.version;
        if ((project.isEmpty() && pin.isEmpty()) || (!project.isEmpty() && !idPattern.match(project).hasMatch()) ||
            (!pin.isEmpty() && !idPattern.match(pin).hasMatch())) {
            m_verificationError = tr("A required dependency has no valid project or version reference.");
            break;
        }
        if (++m_requiredEdges > 256) {
            m_verificationError = tr("This version has too many required dependencies to install together.");
            break;
        }

        auto resolved = getOverride(dependency, provider);
        const auto key = resolved.addonId.toString() + '/' + resolved.version;
        if (!m_queuedRequirements.contains(key)) {
            m_queuedRequirements.insert(key);
            requirements.append(std::move(resolved));
        }
    }

    return requirements;
}

void GetModDependenciesTask::queueRequirement(const ModPlatform::Dependency& requirement,
                                              ModPlatform::ResourceProvider provider,
                                              int level)
{
    auto task = prepareDependencyTask(requirement, provider, level);
    if (m_verifyCandidates && !requirement.version.isEmpty()) {
        // Resolve pins before making a channel choice for a project-only requirement.
        m_queue.prepend(std::move(task));
    } else {
        addTask(std::move(task));
    }
}

void GetModDependenciesTask::acceptVerifiedVersion(const std::shared_ptr<PackDependency>& dep, int level)
{
    const auto provider = dep->pack->provider;
    const auto project = dep->version.addonId.toString();
    const auto file = dep->version.fileId.toString();
    if (dep->dependency.addonId.toString().isEmpty()) {
        // Resolve a version-only reference to its project before checking its
        // other releases against the local files, just like a direct pin.
        const auto requirement = getOverride({ .addonId = dep->version.addonId, .type = dep->dependency.type, .version = file }, provider);
        const auto key = requirement.addonId.toString() + '/' + requirement.version;
        m_packDependencies.removeOne(dep);
        if (!m_queuedRequirements.contains(key)) {
            m_queuedRequirements.insert(key);
            queueRequirement(requirement, provider, level);
        }
        return;
    }

    if (auto existing = m_verifiedVersions.constFind(project); existing != m_verifiedVersions.cend()) {
        m_packDependencies.removeOne(dep);
        if (!dep->dependency.version.isEmpty() && *existing != dep->dependency.version) {
            emitFailed(tr("Required dependencies specify conflicting versions of project %1.").arg(project));
        }
        return;
    }
    if (level == 0 || m_verifiedVersions.size() - m_selected.size() >= 31) {
        emitFailed(tr("This version has too many required dependencies to install together."));
        return;
    }

    m_verifiedVersions.insert(project, file);
    const auto requirements = getDependenciesForVersion(dep->version, provider);
    if (!m_verificationError.isEmpty()) {
        emitFailed(m_verificationError);
        return;
    }
    for (const auto& requirement : requirements) {
        queueRequirement(requirement, provider, level - 1);
    }
}

Task::Ptr GetModDependenciesTask::getProjectInfoTask(const std::shared_ptr<PackDependency>& pDep)
{
    auto provider = pDep->pack->provider;
    auto [info, responseInfo] = getAPI(provider)->getProjectTask(pDep->pack->addonId.toString(), false, false, !m_verifyCandidates);
    if (m_verifyCandidates) {
        connect(info.get(), &NetJob::succeeded, this, [this, responseInfo, pDep] {
            if (responseInfo->addonId != pDep->dependency.addonId || responseInfo->provider != pDep->pack->provider ||
                responseInfo->resourceType != ModPlatform::ResourceType::Mod) {
                emitFailed(tr("A required dependency does not match its Modrinth project."));
                return;
            }
            *pDep->pack = *responseInfo;
        });
        return info;
    }
    connect(info.get(), &NetJob::succeeded, this, [responseInfo, pDep] { *pDep->pack = *responseInfo; });
    QObject::connect(info.get(), &NetJob::failed, this, [this, info, pDep] {
        logWarning(tr("Failed to fetch information for dependency %1, it will not be installed.").arg(pDep->pack->addonId.toString()));
        removePack(pDep->pack->addonId);
        m_failed.remove(info.get());
    });
    return info;
}

void GetModDependenciesTask::subTaskFailed(Task::Ptr task, const QString& msg)
{
    if (m_verifyCandidates) {
        SequentialTask::subTaskFailed(task, msg);
        return;
    }
    ConcurrentTask::subTaskFailed(task, msg);
    m_failed.remove(task.get());
}

Task::Ptr GetModDependenciesTask::prepareDependencyTask(const ModPlatform::Dependency& dep,
                                                        const ModPlatform::ResourceProvider providerName,
                                                        int level)
{
    auto pDep = std::make_shared<PackDependency>();
    pDep->dependency = dep;
    pDep->pack = std::make_shared<ModPlatform::IndexedPack>();
    pDep->pack->addonId = dep.addonId;
    pDep->pack->provider = providerName;

    m_packDependencies.append(pDep);

    auto provider = providerName;

    auto tasks = makeShared<SequentialTask>(
        QString("DependencyInfo: %1").arg(dep.addonId.toString().isEmpty() ? dep.version : dep.addonId.toString()));

    if (!dep.addonId.toString().isEmpty()) {
        tasks->addTask(getProjectInfoTask(pDep));
    }

    ResourceAPI::DependencySearchArgs args = {
        .dependency = dep, .mcVersion = m_version, .loader = m_loaderType, .includeChangelog = true
    };
    ResourceAPI::Callback<ModPlatform::IndexedVersion> callbacks;
    if (m_verifyCandidates) {
        // The project catalog lets the caller detect differing installed
        // versions even when a required edge pins a specific file.
        if (!dep.addonId.toString().isEmpty()) {
            args.dependency.version.clear();
        }
        args.includeChangelog = false;
        args.useApiHeaders = false;
        args.selectVersion = [this, pDep](const auto& candidates) {
            if (!isRunning()) {
                return ModPlatform::IndexedVersion{};
            }
            const auto project = pDep->dependency.addonId.toString();
            if (auto existing = m_verifiedVersions.constFind(project); existing != m_verifiedVersions.cend()) {
                return ModPlatform::IndexedVersion{ .addonId = project, .fileId = *existing };
            }
            auto choice = m_verifyCandidates(pDep->dependency, candidates);
            if (!choice) {
                m_verificationError = choice.error();
                return ModPlatform::IndexedVersion{};
            }
            pDep->installed = choice->installed;
            return std::move(choice->version);
        };
        callbacks.onSucceed = [this, pDep, level](const auto& version) {
            if (!isRunning()) {
                return;
            }
            if (!version.fileId.isValid()) {
                emitFailed(m_verificationError.isEmpty() ? tr("Could not resolve a required dependency.") : m_verificationError);
                return;
            }
            pDep->version = version;
            acceptVerifiedVersion(pDep, level);
        };
        callbacks.onFail = [this](const QString& reason, int) {
            if (isRunning()) {
                emitFailed(reason.isEmpty() ? tr("Could not resolve a required dependency.") : reason);
            }
        };
        auto version = getAPI(provider)->getDependencyVersion(args, callbacks);
        if (auto* netJob = dynamic_cast<NetJob*>(version.get())) {
            netJob->setAskRetry(false);
        }
        tasks->addTask(version);
        return tasks;
    }
    callbacks.onFail = [](const QString& reason, int) {
        qCritical() << tr("A network error occurred. Could not load project dependencies:%1").arg(reason);
    };
    callbacks.onSucceed = [dep, provider, pDep, level, this](auto& pack) {
        pDep->version = pack;
        if (!pDep->version.addonId.isValid()) {
            if (m_loaderType.contains(ModLoaderType::Quilt)) {  // falback for quilt
                auto overide = ModPlatform::getOverrideDeps();
                auto isQuiltFallback = [dep, provider](const auto& o) { return o.provider == provider && dep.addonId == o.quilt; };
                auto over = std::ranges::find_if(overide, isQuiltFallback);
                if (over != overide.cend()) {
                    removePack(dep.addonId);
                    addTask(prepareDependencyTask({ .addonId = over->fabric, .type = dep.type, .version = "" }, provider, level));
                    return;
                }
            }
            logWarning(tr("Dependency %1 could not be resolved to a valid project, it will not be installed.").arg(dep.addonId.toString()));
            removePack(dep.addonId);
            return;
        }
        pDep->version.isCurrentlySelected = true;
        pDep->pack->versions = { pDep->version };
        pDep->pack->versionsLoaded = true;

        if (level == 0) {
            logWarning(tr("Dependency %1 was skipped because the dependency chain is too deep.").arg(dep.addonId.toString()));
            removePack(dep.addonId);
            return;
        }
        if (dep.addonId.toString().isEmpty() && !pDep->version.addonId.toString().isEmpty()) {
            pDep->pack->addonId = pDep->version.addonId;
            auto overrideDep = getOverride({ .addonId = pDep->version.addonId, .type = pDep->dependency.type, .version = "" }, provider);
            if (overrideDep.addonId != pDep->version.addonId) {
                removePack(pDep->version.addonId);
                addTask(prepareDependencyTask(overrideDep, provider, level));
            } else {
                addTask(getProjectInfoTask(pDep));
            }
        }
        if (isLocalyInstalled(pDep)) {
            removePack(pDep->version.addonId);
            return;
        }
        for (const auto& dependency : getDependenciesForVersion(pDep->version, provider)) {
            addTask(prepareDependencyTask(dependency, provider, level - 1));
        }
    };

    auto version = getAPI(provider)->getDependencyVersion(args, callbacks);
    if (auto* netJob = dynamic_cast<NetJob*>(version.get())) {
        netJob->setAskRetry(false);
    }
    QObject::connect(version.get(), &NetJob::failed, this, [this, pDep] {
        logWarning(tr("Failed to resolve dependency %1, it will not be installed. The mod may not work correctly without it.")
                       .arg(pDep->pack->addonId.toString()));
        removePack(pDep->pack->addonId);
    });
    tasks->addTask(version);
    return tasks;
}

void GetModDependenciesTask::removePack(const QVariant& addonId)
{
    auto pred = [addonId](const std::shared_ptr<PackDependency>& v) { return v->pack->addonId == addonId; };
    m_packDependencies.removeIf(pred);
}

auto GetModDependenciesTask::getExtraInfo() -> QHash<QString, PackDependencyExtraInfo>
{
    QHash<QString, PackDependencyExtraInfo> rby;
    auto fullList = m_selected + m_packDependencies;
    for (auto& mod : fullList) {
        auto addonId = mod->pack->addonId;
        auto provider = mod->pack->provider;
        auto version = mod->version.fileId;
        auto reqNames = QStringList();
        auto reqIds = QStringList();
        for (auto& smod : fullList) {
            if (provider != smod->pack->provider) {
                continue;
            }
            auto deps = smod->version.dependencies;
            auto isRequiredByOther = [addonId, provider, version](const ModPlatform::Dependency& d) {
                return d.type == ModPlatform::DependencyType::REQUIRED &&
                       (provider == ModPlatform::ResourceProvider::MODRINTH && d.addonId.toString().isEmpty() ? version == d.version
                                                                                                              : d.addonId == addonId);
            };
            if (std::ranges::any_of(deps, isRequiredByOther)) {
                reqNames.append(smod->pack->name);
                reqIds.append(smod->version.fileId.toString());
            }
        }
        rby[addonId.toString()] = { .maybeInstalled = maybeInstalled(mod), .requiredByNames = reqNames, .requiredByIds = reqIds };
    }
    return rby;
}

bool GetModDependenciesTask::isLocalyInstalled(const std::shared_ptr<PackDependency>& pDep)
{
    auto isAlreadySelected = [pDep](const std::shared_ptr<PackDependency>& i) {
        return !i->version.fileName.isEmpty() && laxCompare(i->version.fileName, pDep->version.fileName);
    };
    auto isExistingFile = [pDep](const QString& i) { return !i.isEmpty() && laxCompare(i, pDep->version.fileName); };
    auto isKnownFile = [pDep](const std::shared_ptr<PackDependency>& i) {
        return pDep->pack->addonId != i->pack->addonId && !i->version.fileName.isEmpty() &&
               laxCompare(pDep->version.fileName, i->version.fileName);
    };

    return pDep->version.fileName.isEmpty() || std::ranges::any_of(m_selected, isAlreadySelected) ||  // check the selected versions
           std::ranges::any_of(m_modsFileNames, isExistingFile) ||                                    // check the existing mods
           std::ranges::any_of(m_packDependencies, isKnownFile);                                      // check loaded dependencies
}

bool GetModDependenciesTask::maybeInstalled(const std::shared_ptr<PackDependency>& pDep)
{
    auto isExistingFileLoose = [pDep](const QString& i) { return !i.isEmpty() && laxCompare(i, pDep->version.fileName, true); };
    return std::ranges::any_of(m_modsFileNames, isExistingFileLoose);  // check the existing mods
}

// SPDX-License-Identifier: GPL-3.0-only

#include "Library.h"

#include <QJsonArray>
#include <QRegularExpression>
#include "Application.h"
#include "InstanceImportTask.h"
#include "InstanceList.h"
#include "meta/Index.h"
#include "meta/VersionList.h"
#include "minecraft/PackProfile.h"
#include "minecraft/VanillaInstanceCreationTask.h"

namespace Sheep {

QJsonArray Library::instances() const
{
    QJsonArray result;
    auto list = APPLICATION->instances();
    for (int i = 0; i < list->count(); ++i) {
        auto instance = list->at(i);
        auto profile = instance->getPackProfile();
        result.append(QJsonObject{
            { "id", instance->id() }, { "name", instance->name() },
            { "path", QDir(instance->instanceRoot()).absolutePath() },
            { "group", list->getInstanceGroup(instance->id()) },
            { "lastLaunch", qMax<qint64>(0, instance->lastLaunch()) },
            { "version", profile->storedComponentVersion("net.minecraft") }, { "icon", instance->iconKey() },
        });
    }
    return result;
}

static bool validLabel(const QJsonValue& value, bool allowEmpty = false)
{
    const auto text = value.toString().trimmed();
    static const QRegularExpression controls(QStringLiteral("[\\x00-\\x1f]"));
    return value.isString() && (allowEmpty || !text.isEmpty()) && text.size() <= 128 && !text.contains(controls);
}

QString Library::edit(const QString& id, const QJsonObject& params, bool rename)
{
    auto* list = APPLICATION->instances();
    auto* instance = list->getInstanceById(id);
    if (!instance || instance->id() != id || instance->isRunning())
        return tr("Unknown or running instance.");
    const auto value = params.value(rename ? "name" : "group");
    if (!validLabel(value, !rename))
        return tr("Invalid name or group.");
    if (rename) {
        instance->setName(value.toString().trimmed());
        instance->saveNow();
    } else {
        list->setInstanceGroup(id, value.toString().trimmed());
    }
    return {};
}

void Library::create(const QJsonObject& params, bool importPack, Reply reply)
{
    if (creating)
        return reply({}, tr("Another instance is being created."));
    const auto name = params.value("name").toString().trimmed();
    const auto group = params.value("group").toString().trimmed();
    if (!validLabel(params.value("name")) || name == "." || name == ".." ||
        (params.contains("group") && !validLabel(params.value("group"), true)))
        return reply({}, tr("Choose a valid instance name and group."));

    if (importPack) {
        const QFileInfo archive(params.value("path").toString());
        if (!archive.isAbsolute() || !archive.isFile() || !archive.isReadable() || archive.suffix().toLower() != "mrpack")
            return reply({}, tr("Choose a readable local .mrpack file."));
        creating = true;
        stage(new InstanceImportTask(QUrl::fromLocalFile(archive.absoluteFilePath()), false), name, group, std::move(reply));
        return;
    }

    const auto version = params.value("version").toString();
    if (version.isEmpty())
        return reply({}, tr("Choose a Minecraft version."));
    creating = true;
    catalog.versions([this, version, name, group, reply](QJsonObject, QString error) {
        const auto list = APPLICATION->metadataIndex()->get("net.minecraft");
        if (!error.isEmpty() || !list->hasVersion(version)) {
            creating = false;
            return reply({}, error.isEmpty() ? tr("Unknown Minecraft version.") : error);
        }
        stage(new VanillaCreationTask(list->getVersion(version)), name, group, reply);
    });
}

void Library::stage(InstanceTask* task, const QString& name, const QString& group, Reply reply)
{
    task->setName(name);
    task->setIcon("default");
    auto* list = APPLICATION->instances();
    auto* staging = list->wrapInstanceTask(task);
    staging->setParent(this);
    // Prism generates a unique directory ID at commit, including for identical names.
    connect(list, &InstanceList::instanceSelectRequest, staging, [staging](const QString& id) {
        staging->setProperty("createdId", id);
    });
    connect(staging, &Task::finished, this, [this, staging, group, reply] {
        creating = false;
        staging->deleteLater();
        const auto id = staging->property("createdId").toString();
        if (!staging->wasSuccessful())
            return reply({}, staging->failReason());
        if (id.isEmpty())
            return reply({}, tr("Prism did not return an instance ID."));
        // A first commit can trigger lazy loading of the existing group file.
        // Assign the group after that reload, once the new ID is registered.
        if (!group.isEmpty())
            APPLICATION->instances()->setInstanceGroup(id, group);
        reply({ { "id", id } }, {});
    });
    staging->start();
}

}  // namespace Sheep

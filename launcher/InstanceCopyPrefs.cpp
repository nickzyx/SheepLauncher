//
// Created by marcelohdez on 10/22/22.
//

#include "InstanceCopyPrefs.h"
#include <QRegularExpression>

bool InstanceCopyPrefs::allTrue() const
{
    return copySaves && keepPlaytime && copyGameOptions && copyResourcePacks && copyShaderPacks && copyServers && copyMods &&
           copyScreenshots;
}

// Returns a single RegEx string of the selected folders/files to filter out (ex: ".minecraft/saves|.minecraft/server.dat")
QString InstanceCopyPrefs::getSelectedFiltersAsRegex() const
{
    return getSelectedFiltersAsRegex({});
}
QString InstanceCopyPrefs::getSelectedFiltersAsRegex(const QStringList& additionalFilters) const
{
    QStringList filters;

    if (!copySaves)
        filters << "saves";

    if (!copyGameOptions)
        filters << "options.txt";

    if (!copyResourcePacks)
        filters << "resourcepacks"
                << "texturepacks";

    if (!copyShaderPacks)
        filters << "shaderpacks";

    if (!copyServers)
        filters << "servers.dat"
                << "servers.dat_old"
                << "server-resource-packs";

    if (!copyMods)
        filters << "coremods"
                << "mods"
                << "config";

    if (!copyScreenshots)
        filters << "screenshots";

    for (auto filter : additionalFilters) {
        filters << filter;
    }

    // Match whole entries only. For example, excluding mods must leave mods-backup intact.
    if (filters.isEmpty())
        return {};
    for (auto& filter : filters)
        filter = QRegularExpression::escape(filter);
    return "^[.]?minecraft/(?:" + filters.join('|') + ")(?:/|$)";
}

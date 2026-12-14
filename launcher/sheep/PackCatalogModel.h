// SPDX-License-Identifier: GPL-3.0-only
#pragma once

#include <QAbstractListModel>
#include <QJsonArray>
#include <QJsonObject>
#include <algorithm>
#include <optional>

#include "BuildConfig.h"

namespace Sheep {

// Expose the validated catalog to Prism's provider filters without starting a second download.
template <typename Pack>
class PackCatalogModel final : public QAbstractListModel {
   public:
    explicit PackCatalogModel(const QList<Pack>& packs) : m_packs(packs) {}

    int rowCount(const QModelIndex& parent = {}) const override { return parent.isValid() ? 0 : static_cast<int>(m_packs.size()); }

    QVariant data(const QModelIndex& index, int role) const override
    {
        if (role != Qt::UserRole || !index.isValid() || index.row() >= m_packs.size()) {
            return {};
        }
        return QVariant::fromValue(m_packs.at(index.row()));
    }

    template <typename Filter>
    QJsonObject page(const QString& query, std::optional<typename Filter::Sorting> sorting, int offset, int size)
    {
        Filter filter;
        filter.setSourceModel(this);
        filter.setSearchTerm(query);
        if (sorting) {
            filter.setSorting(*sorting);
            filter.sort(0, Qt::DescendingOrder);
        }
        const auto end = std::min<qint64>(filter.rowCount(), static_cast<qint64>(offset) + size);
        QJsonArray projects;
        for (int i = offset; i < end; ++i) {
            const auto& pack = m_packs.at(filter.mapToSource(filter.index(i, 0)).row());
            auto description = pack.description;
            if constexpr (requires { pack.synopsis; }) {
                if (!pack.synopsis.isEmpty()) {
                    description = pack.synopsis;
                }
            }
            QString logoUrl;
            if constexpr (requires { pack.art; }) {
                for (const auto& art : pack.art) {
                    if (art.type == "square" && !art.url.isEmpty()) {
                        logoUrl = art.url;
                        break;
                    }
                }
            } else {
                logoUrl = BuildConfig.ATL_DOWNLOAD_SERVER_URL + "launcher/images/" + pack.safeName;
            }
            projects.append(QJsonObject{
                { "id", QString::number(pack.id) },
                { "name", pack.name },
                { "description", description },
                { "logoUrl", logoUrl },
            });
        }
        QJsonObject result{ { "projects", projects } };
        if (end < filter.rowCount()) {
            result.insert("nextOffset", end);
        }
        return result;
    }

   private:
    const QList<Pack>& m_packs;
};

}  // namespace Sheep

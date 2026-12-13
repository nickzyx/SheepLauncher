// SPDX-License-Identifier: GPL-3.0-only
#pragma once

#include <QByteArray>
#include <QString>
#include <memory>
#include <optional>
#include <tag_compound.h>
#include <tag_list.h>

namespace ServerList {

struct Server {
    enum class AcceptsTextures : int { ASK = 0, ALWAYS = 1, NEVER = 2 };

    Server() = default;
    Server(const QString& name, const QString& address);
    explicit Server(const nbt::tag_compound& entry);

    QString m_name;
    QString m_address;
    AcceptsTextures m_acceptsTextures = AcceptsTextures::ASK;
    QByteArray m_icon;

    void serialize(nbt::tag_compound& entry) const;
    static void edit(nbt::tag_compound& entry,
                     const QString& name,
                     const QString& address,
                     std::optional<AcceptsTextures> textures);
};

std::unique_ptr<nbt::tag_compound> decode(const QByteArray& contents);
QByteArray encode(const nbt::tag_compound& document);
nbt::tag_list* entries(nbt::tag_compound& document, bool createIfMissing = false);

}

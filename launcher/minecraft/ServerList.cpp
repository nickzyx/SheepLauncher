// SPDX-License-Identifier: GPL-3.0-only
#include "ServerList.h"

#include <io/stream_reader.h>
#include <io/stream_writer.h>
#include <sstream>
#include <tag_primitive.h>
#include <tag_string.h>

namespace ServerList {
namespace {

QString readString(const nbt::tag_compound& entry, const char* name)
{
    return entry.has_key(name, nbt::tag_type::String)
        ? QString::fromUtf8(entry.at(name).as<nbt::tag_string>().get())
        : QString{};
}

}

Server::Server(const QString& name, const QString& address) : m_name(name), m_address(address) {}

Server::Server(const nbt::tag_compound& entry)
    : m_name(readString(entry, "name")), m_address(readString(entry, "ip")),
      m_icon(QByteArray::fromBase64(readString(entry, "icon").toLatin1()))
{
    if (entry.has_key("acceptTextures", nbt::tag_type::Byte)) {
        const bool accepts = entry.at("acceptTextures").as<nbt::tag_byte>().get();
        m_acceptsTextures = accepts ? AcceptsTextures::ALWAYS : AcceptsTextures::NEVER;
    }
}

void Server::edit(nbt::tag_compound& entry,
                  const QString& name,
                  const QString& address,
                  std::optional<AcceptsTextures> textures)
{
    entry.put("name", name.trimmed().toUtf8().toStdString());
    entry.put("ip", address.trimmed().toUtf8().toStdString());
    if (textures == AcceptsTextures::ASK)
        entry.erase("acceptTextures");
    else if (textures)
        entry.put("acceptTextures", nbt::tag_byte(*textures == AcceptsTextures::ALWAYS));
}

void Server::serialize(nbt::tag_compound& entry) const
{
    edit(entry, m_name, m_address, m_acceptsTextures);
    if (!m_icon.isEmpty())
        entry.put("icon", m_icon.toBase64().toStdString());
}

std::unique_ptr<nbt::tag_compound> decode(const QByteArray& contents)
{
    try {
        std::istringstream stream(contents.toStdString());
        auto [name, document] = nbt::io::read_compound(stream);
        return name.empty() ? std::move(document) : nullptr;
    } catch (const std::exception&) {
        return {};
    }
}

QByteArray encode(const nbt::tag_compound& document)
{
    std::ostringstream stream;
    nbt::io::write_tag("", document, stream);
    return QByteArray::fromStdString(stream.str());
}

nbt::tag_list* entries(nbt::tag_compound& document, bool createIfMissing)
{
    if (createIfMissing && !document.has_key("servers"))
        document.put("servers", nbt::tag_list(nbt::tag_type::Compound));
    if (!document.has_key("servers", nbt::tag_type::List))
        return nullptr;
    auto& list = document.at("servers").as<nbt::tag_list>();
    return list.size() && list.el_type() != nbt::tag_type::Compound ? nullptr : &list;
}

}

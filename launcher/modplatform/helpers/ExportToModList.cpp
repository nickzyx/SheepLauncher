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
#include "ExportToModList.h"
#include <QHash>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QRegularExpression>
#include <QStringView>
#include <QUrl>
#include <limits>
#include <utility>

namespace {
class Output {
   public:
    explicit Output(qsizetype maxBytes) : remaining(maxBytes) {}

    bool append(QStringView chunk)
    {
        const auto bytes = chunk.toUtf8().size();
        if (bytes > remaining)
            return false;
        remaining -= bytes;
        text.append(chunk);
        return true;
    }

    QString take() { return std::move(text); }

   private:
    qsizetype remaining;
    QString text = QStringLiteral("");
};

QString linkHomepage(const Mod* mod)
{
    const auto raw = mod->homepage();
    if (raw.size() > 8192)
        return {};
    const QUrl url(raw, QUrl::StrictMode);
    if (!url.isValid() || (url.scheme() != "http" && url.scheme() != "https") || url.host().isEmpty() ||
        url.authority(QUrl::FullyEncoded).contains(u'@'))
        return {};
    const auto encoded = url.toEncoded();
    return encoded.size() <= 8192 ? QString::fromLatin1(encoded) : QString{};
}

std::optional<QString> toHTML(const QList<Mod*>& mods, ExportToModList::OptionalData extraData, qsizetype maxBytes)
{
    Output output(maxBytes);
    if (!output.append(u"<html><body><ul>"))
        return std::nullopt;
    for (auto* mod : mods) {
        auto meta = mod->metadata();
        auto modName = mod->name().toHtmlEscaped();
        if ((extraData & ExportToModList::Url) != 0) {
            auto url = linkHomepage(mod).toHtmlEscaped();
            if (!url.isEmpty()) {
                modName = QString("<a href=\"%1\">%2</a>").arg(url, modName);
            }
        }
        auto line = modName;
        if ((extraData & ExportToModList::Version) != 0) {
            auto ver = mod->version();
            if (ver.isEmpty() && meta != nullptr) {
                ver = meta->version().toString();
            }
            if (!ver.isEmpty()) {
                line += QString(" [%1]").arg(ver.toHtmlEscaped());
            }
        }
        if ((extraData & ExportToModList::Authors) != 0 && !mod->authors().isEmpty()) {
            line += " by " + mod->authors().join(", ").toHtmlEscaped();
        }
        if ((extraData & ExportToModList::FileName) != 0) {
            line += QString(" (%1)").arg(mod->fileinfo().fileName().toHtmlEscaped());
        }

        if (!output.append(QString("\n\t<li>%1</li>").arg(line)))
            return std::nullopt;
    }
    if (!output.append(u"\n</ul></body></html>"))
        return std::nullopt;
    return output.take();
}

QString toMarkdownEscaped(QString src)
{
    src.replace(u'\r', u' ');
    src.replace(u'\n', u' ');
    for (auto ch : "\\`*_{}[]<>()#+-.!|") {
        src.replace(ch, QString("\\%1").arg(ch));
    }
    return src;
}

std::optional<QString> toMarkdown(const QList<Mod*>& mods, ExportToModList::OptionalData extraData, qsizetype maxBytes)
{
    Output output(maxBytes);
    bool first = true;
    for (auto* mod : mods) {
        auto meta = mod->metadata();
        auto modName = toMarkdownEscaped(mod->name());
        if ((extraData & ExportToModList::Url) != 0) {
            auto url = linkHomepage(mod);
            if (!url.isEmpty()) {
                modName = QString("[%1](<%2>)").arg(modName, url);
            }
        }
        auto line = modName;
        if ((extraData & ExportToModList::Version) != 0) {
            auto ver = toMarkdownEscaped(mod->version());
            if (ver.isEmpty() && meta != nullptr) {
                ver = toMarkdownEscaped(meta->version().toString());
            }
            if (!ver.isEmpty()) {
                line += QString(" [%1]").arg(ver);
            }
        }
        if ((extraData & ExportToModList::Authors) != 0 && !mod->authors().isEmpty()) {
            line += " by " + toMarkdownEscaped(mod->authors().join(", "));
        }
        if ((extraData & ExportToModList::FileName) != 0) {
            line += QString(" (%1)").arg(toMarkdownEscaped(mod->fileinfo().fileName()));
        }
        if ((!first && !output.append(u"\n")) || !output.append("- " + line))
            return std::nullopt;
        first = false;
    }
    return output.take();
}

std::optional<QString> toPlainTXT(const QList<Mod*>& mods, ExportToModList::OptionalData extraData, qsizetype maxBytes)
{
    Output output(maxBytes);
    bool first = true;
    for (auto* mod : mods) {
        auto meta = mod->metadata();
        auto modName = mod->name();

        auto line = modName;
        if ((extraData & ExportToModList::Url) != 0) {
            auto url = linkHomepage(mod);
            if (!url.isEmpty()) {
                line += QString(" (%1)").arg(url);
            }
        }
        if ((extraData & ExportToModList::Version) != 0) {
            auto ver = mod->version();
            if (ver.isEmpty() && meta != nullptr) {
                ver = meta->version().toString();
            }
            if (!ver.isEmpty()) {
                line += QString(" [%1]").arg(ver);
            }
        }
        if (((extraData & ExportToModList::Authors) != 0) && !mod->authors().isEmpty()) {
            line += " by " + mod->authors().join(", ");
        }
        if ((extraData & ExportToModList::FileName) != 0) {
            line += QString(" (%1)").arg(mod->fileinfo().fileName());
        }
        if ((!first && !output.append(u"\n")) || !output.append(line))
            return std::nullopt;
        first = false;
    }
    return output.take();
}

std::optional<QString> toJSON(const QList<Mod*>& mods, ExportToModList::OptionalData extraData, qsizetype maxBytes)
{
    Output output(maxBytes);
    if (!output.append(u"["))
        return std::nullopt;
    bool first = true;
    for (auto* mod : mods) {
        auto meta = mod->metadata();
        auto modName = mod->name();
        QJsonObject line;
        line["name"] = modName;
        if ((extraData & ExportToModList::Url) != 0) {
            auto url = linkHomepage(mod);
            if (!url.isEmpty()) {
                line["url"] = url;
            }
        }
        if ((extraData & ExportToModList::Version) != 0) {
            auto ver = mod->version();
            if (ver.isEmpty() && meta != nullptr) {
                ver = meta->version().toString();
            }
            if (!ver.isEmpty()) {
                line["version"] = ver;
            }
        }
        if (((extraData & ExportToModList::Authors) != 0) && !mod->authors().isEmpty()) {
            line["authors"] = QJsonArray::fromStringList(mod->authors());
        }
        if ((extraData & ExportToModList::FileName) != 0) {
            line["filename"] = mod->fileinfo().fileName();
        }
        const auto json = QJsonDocument(line).toJson(QJsonDocument::Compact);
        if (!output.append(first ? u"\n  " : u",\n  ") || !output.append(QString::fromUtf8(json)))
            return std::nullopt;
        first = false;
    }
    if (!output.append(first ? u"]\n" : u"\n]\n"))
        return std::nullopt;
    return output.take();
}

QString escapeCsvField(QString value)
{
    const auto leading = value.trimmed().normalized(QString::NormalizationForm_KC);
    if ((!leading.isEmpty() && QStringLiteral("=+-@").contains(leading.front())) ||
        value.startsWith(u'\t') || value.startsWith(u'\r') || value.startsWith(u'\n'))
        value.prepend(u'\'');
    if (value.contains(',') || value.contains('"') || value.contains('\n') || value.contains('\r')) {
        value.replace(u'"', QStringLiteral("\"\""));
        return '"' + value + '"';
    }
    return value;
}

std::optional<QString> toCSV(const QList<Mod*>& mods, ExportToModList::OptionalData extraData, qsizetype maxBytes)
{
    Output output(maxBytes);
    bool first = true;
    for (auto* mod : mods) {
        QStringList data;
        auto meta = mod->metadata();
        auto modName = mod->name();

        data << modName;
        if ((extraData & ExportToModList::Url) != 0) {
            data << linkHomepage(mod);
        }
        if ((extraData & ExportToModList::Version) != 0) {
            auto ver = mod->version();
            if (ver.isEmpty() && meta != nullptr) {
                ver = meta->version().toString();
            }
            data << ver;
        }
        if ((extraData & ExportToModList::Authors) != 0) {
            data << mod->authors().join(",");
        }
        if ((extraData & ExportToModList::FileName) != 0) {
            data << mod->fileinfo().fileName();
        }
        for (auto& field : data)
            field = escapeCsvField(std::move(field));
        if ((!first && !output.append(u"\n")) || !output.append(data.join(",")))
            return std::nullopt;
        first = false;
    }
    return output.take();
}
}  // namespace
namespace ExportToModList {

std::optional<QString> exportToModList(const QList<Mod*>& mods, Formats format, OptionalData extraData, qsizetype maxBytes)
{
    switch (format) {
        case HTML:
            return toHTML(mods, extraData, maxBytes);
        case MARKDOWN:
            return toMarkdown(mods, extraData, maxBytes);
        case PLAINTXT:
            return toPlainTXT(mods, extraData, maxBytes);
        case JSON:
            return toJSON(mods, extraData, maxBytes);
        case CSV:
            return toCSV(mods, extraData, maxBytes);
        default:
            return std::nullopt;
    }
}

std::optional<QString> exportToModList(const QList<Mod*>& mods, const QString& lineTemplate, qsizetype maxBytes)
{
    static const QRegularExpression placeholder(QStringLiteral(R"(\{(name|mod_id|url|version|authors|filename)\})"));
    Output output(maxBytes);
    bool first = true;
    for (auto* mod : mods) {
        auto ver = mod->version();
        if (ver.isEmpty() && mod->metadata())
            ver = mod->metadata()->version().toString();
        const QHash<QString, QString> fields{
            {"name", mod->name()}, {"mod_id", mod->modId()}, {"url", linkHomepage(mod)},
            {"version", ver}, {"authors", mod->authors().join(", ")}, {"filename", mod->fileinfo().fileName()},
        };
        if (!first && !output.append(u"\n"))
            return std::nullopt;
        first = false;
        auto matches = placeholder.globalMatch(lineTemplate);
        const QStringView line{lineTemplate};
        qsizetype offset = 0;
        while (matches.hasNext()) {
            const auto match = matches.next();
            const auto start = match.capturedStart();
            if (!output.append(line.mid(offset, start - offset)) || !output.append(fields.value(match.captured(1))))
                return std::nullopt;
            offset = match.capturedEnd();
        }
        if (!output.append(line.mid(offset)))
            return std::nullopt;
    }
    return output.take();
}

QString exportToModList(const QList<Mod*>& mods, Formats format, OptionalData extraData)
{
    return exportToModList(mods, format, extraData, std::numeric_limits<qsizetype>::max()).value_or(QString{});
}

QString exportToModList(const QList<Mod*>& mods, const QString& lineTemplate)
{
    return exportToModList(mods, lineTemplate, std::numeric_limits<qsizetype>::max()).value_or(QString{});
}
}  // namespace ExportToModList

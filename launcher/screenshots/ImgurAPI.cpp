// SPDX-License-Identifier: GPL-3.0-only
/*
 *  Prism Launcher - Minecraft Launcher
 *  Copyright (c) 2022 flowln <flowlnlnln@gmail.com>
 *  Copyright (C) 2022 Sefa Eyeoglu <contact@scrumplex.net>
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
 *
 * This file incorporates work covered by the following copyright and
 * permission notice:
 *
 *      Copyright 2013-2021 MultiMC Contributors
 *
 *      Licensed under the Apache License, Version 2.0 (the "License");
 *      you may not use this file except in compliance with the License.
 *      You may obtain a copy of the License at
 *
 *          http://www.apache.org/licenses/LICENSE-2.0
 *
 *      Unless required by applicable law or agreed to in writing, software
 *      distributed under the License is distributed on an "AS IS" BASIS,
 *      WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 *      See the License for the specific language governing permissions and
 *      limitations under the License.
 */

#include "ImgurAPI.h"

#include "BuildConfig.h"
#include "net/RPCSink.h"
#include "net/RawHeaderProxy.h"

#include <QDebug>
#include <QFile>
#include <QHttpMultiPart>
#include <QHttpPart>
#include <QJsonDocument>
#include <QJsonObject>
#include <QList>
#include <QNetworkRequest>
#include <QStringList>
#include <QUrl>
#include <expected>
#include <memory>
#include "Json.h"

namespace ImgurAPI {

std::pair<Net::Request::Ptr, QString*> makeUpload(ScreenShot::Ptr shot)
{
    return makeUpload(std::move(shot), QUrl(BuildConfig.IMGUR_BASE_URL), BuildConfig.IMGUR_CLIENT_ID, {});
}

std::pair<Net::Request::Ptr, QString*> makeUpload(ScreenShot::Ptr shot,
                                                  const QUrl& base,
                                                  const QString& clientId,
                                                  const QByteArray& bytes)
{
    auto getPayload = [shot, bytes] -> std::expected<QHttpMultiPart*, QString> {
        auto multipart = std::make_unique<QHttpMultiPart>(QHttpMultiPart::FormDataType);
        QHttpPart filePart;
        if (bytes.isNull()) {
            auto* file = new QFile(shot->m_file.absoluteFilePath(), multipart.get());
            if (!file->open(QFile::ReadOnly))
                return std::unexpected(QObject::tr("Could not open the selected screenshot for reading."));
            filePart.setBodyDevice(file);
        } else {
            filePart.setBody(bytes);
        }
        const auto name = shot->m_file.fileName();
        const auto jpeg = name.endsWith(".jpg", Qt::CaseInsensitive) || name.endsWith(".jpeg", Qt::CaseInsensitive);
        filePart.setHeader(QNetworkRequest::ContentTypeHeader, jpeg ? "image/jpeg" : "image/png");
        filePart.setHeader(QNetworkRequest::ContentDispositionHeader,
                           jpeg ? R"(form-data; name="image"; filename="screenshot.jpg")"
                                : R"(form-data; name="image"; filename="screenshot.png")");

        QHttpPart typePart;
        typePart.setHeader(QNetworkRequest::ContentDispositionHeader, "form-data; name=\"type\"");
        typePart.setBody("file");

        QHttpPart namePart;
        namePart.setHeader(QNetworkRequest::ContentDispositionHeader, "form-data; name=\"title\"");
        namePart.setBody(bytes.isNull() ? shot->m_file.baseName().toUtf8() : QByteArray("Minecraft screenshot"));

        multipart->append(filePart);
        multipart->append(typePart);
        multipart->append(namePart);
        return multipart.release();
    };
    auto parseFunc = [shot](const QByteArray& response) -> Net::RPC::Sink<QString>::ParseResult {
        auto doc = Json::requireDocument(response);
        if (!doc) {
            return std::unexpected("Invalid json reply");
        }
        auto object = doc->object();
        if (!object.value("success").toBool()) {
            return std::unexpected("Screenshot was not uploaded successfully");
        }
        const auto data = object.value("data").toObject();
        shot->m_imgurId = data.value("id").toString();
        shot->m_url = data.value("link").toString();
        shot->m_imgurDeleteHash = data.value("deletehash").toString();
        return shot->m_url;
    };

    auto dl = Net::Request::makeCustomRequest(
        { .method = Net::HttpMethod::Post, .url = base.resolved(QUrl("image")), .data = getPayload });
    auto sink = std::make_unique<Net::RPC::Sink<QString>>(std::move(parseFunc));
    auto* result = sink->result();
    dl->setSink(std::move(sink));
    dl->addHeaderProxy(std::make_unique<Net::RawHeaderProxy>(QList<Net::HeaderPair>{
        { .headerName = "Authorization", .headerValue = QString("Client-ID %1").arg(clientId).toUtf8() },
        { .headerName = "Accept", .headerValue = "application/json" } }));
    return { dl, result };
}

std::pair<Net::Request::Ptr, AlbumResult*> makeAlbum(const QList<ScreenShot::Ptr>& screenshots)
{
    return makeAlbum(screenshots, QUrl(BuildConfig.IMGUR_BASE_URL), BuildConfig.IMGUR_CLIENT_ID);
}

std::pair<Net::Request::Ptr, AlbumResult*> makeAlbum(const QList<ScreenShot::Ptr>& screenshots,
                                                     const QUrl& base,
                                                     const QString& clientId)
{
    // this payload needs to be generated after the screenshots are uploaded
    auto getPayload = [screenshots]() {
        QStringList hashes;
        for (const auto& shot : screenshots) {
            hashes.append(QString::fromLatin1(QUrl::toPercentEncoding(shot->m_imgurDeleteHash)));
        }
        return "deletehashes=" + hashes.join("&deletehashes=").toUtf8() + "&title=Minecraft%20Screenshots&privacy=hidden";
    };

    auto parseFunc = [](const QByteArray& response) -> Net::RPC::Sink<AlbumResult>::ParseResult {
        auto doc = Json::requireDocument(response);
        if (!doc) {
            return std::unexpected("Invalid json reply");
        }
        auto object = doc->object();
        if (!object.value("success").toBool()) {
            return std::unexpected("Failed to create album");
        }
        return AlbumResult{ .deleteHash = object.value("data").toObject().value("deletehash").toString(),
                            .id = object.value("data").toObject().value("id").toString() };
    };

    auto dl = Net::Request::makeCustomRequest(
        { .method = Net::HttpMethod::Post, .url = base.resolved(QUrl("album")), .data = getPayload });
    auto sink = std::make_unique<Net::RPC::Sink<AlbumResult>>(std::move(parseFunc));
    auto* result = sink->result();
    dl->setSink(std::move(sink));
    dl->addHeaderProxy(std::make_unique<Net::RawHeaderProxy>(QList<Net::HeaderPair>{
        { .headerName = "Content-Type", .headerValue = "application/x-www-form-urlencoded" },
        { .headerName = "Authorization", .headerValue = QString("Client-ID %1").arg(clientId).toUtf8() },
        { .headerName = "Accept", .headerValue = "application/json" } }));
    return { dl, result };
}

}  // namespace ImgurAPI

#include "McClient.h"

#include <QDataStream>
#include <QJsonDocument>
#include <QJsonObject>
#include <QObject>
#include <QTcpSocket>
#include <algorithm>
#include <expected>
#include <utility>

#include "Result.h"

namespace {

// From https://wiki.vg/Protocol#VarInt_and_VarLong
constexpr auto g_varIntValueMask = 0x7F;
constexpr auto g_varIntContinue = 0x80;
constexpr auto maxStatusResponse = 64 * 1024;

void writeVarInt(QByteArray& data, int value)
{
    while ((value & ~g_varIntValueMask) != 0) {  // check if the value is too big to fit in 7 bits
        // Write 7 bits
        data.append(static_cast<uint8_t>((value & ~g_varIntValueMask) | g_varIntContinue));

        // Erase theses 7 bits from the value to write
        // Note: >>> means that the sign bit is shifted with the rest of the number rather than being left alone
        value >>= 7;
    }
    data.append(static_cast<uint8_t>(value));
}

Result<uint8_t> readByte(QByteArray& data)
{
    if (data.isEmpty()) {
        return std::unexpected("No more bytes to read");
    }

    const uint8_t byte = data.at(0);
    data.remove(0, 1);
    return byte;
}

// From https://wiki.vg/Protocol#VarInt_and_VarLong
Result<int> readVarInt(QByteArray& data)
{
    uint32_t value = 0;
    int position = 0;

    while (position < 32) {
        TRY_INTO(const auto& currentByte, readByte(data))
        if (position == 28 && (currentByte & 0xf0) != 0)
            return std::unexpected("VarInt is too big");
        value |= uint32_t(currentByte & g_varIntValueMask) << position;

        if ((currentByte & g_varIntContinue) == 0) {
            break;
        }

        position += 7;
    }

    if (position >= 32) {
        return std::unexpected("VarInt is too big");
    }

    return static_cast<int32_t>(value);
}

void writeUInt16(QByteArray& data, const uint16_t value)
{
    QDataStream stream(&data, QIODeviceBase::Append);
    stream.setByteOrder(QDataStream::BigEndian);
    stream << value;
}

void writeString(QByteArray& data, const QString& value)
{
    const auto bytes = value.toUtf8();
    writeVarInt(data, static_cast<int32_t>(bytes.size()));
    data.append(bytes);
}

}  // namespace

McClient::McClient(QObject* parent, QString domain, QString ip, const uint16_t port)
    : QObject(parent), m_domain(std::move(domain)), m_ip(std::move(ip)), m_port(port)
{}

void McClient::getStatusData()
{
    m_socket.setReadBufferSize(maxStatusResponse + 5);
    qDebug() << "Connecting to socket..";

    connect(&m_socket, &QTcpSocket::connected, this, [this]() {
        qDebug() << "Connected to socket successfully";
        sendRequest();

        connect(&m_socket, &QTcpSocket::readyRead, this, &McClient::readRawResponse);
    });

    connect(&m_socket, &QTcpSocket::errorOccurred, this, [this]() { emitFail("Socket disconnected"); });

    m_socket.connectToHost(m_ip, m_port);
}

void McClient::sendRequest()
{
    QByteArray data;
    writeVarInt(data, 0x00);      // packet ID
    writeVarInt(data, 763);       // hardcoded protocol version (763 = 1.20.1)
    writeString(data, m_domain);  // server address
    writeUInt16(data, m_port);    // server port
    writeVarInt(data, 0x01);      // next state
    writePacketToSocket(data);    // send handshake packet

    writeVarInt(data, 0x00);    // packet ID
    writePacketToSocket(data);  // send status packet
}

void McClient::readRawResponse()
{
    if (m_responseReadState == ResponseReadState::Finished) {
        return;
    }

    if (m_resp.size() + m_socket.bytesAvailable() > maxStatusResponse + 5)
        return emitFail("Status response exceeds the size limit");
    m_resp.append(m_socket.readAll());
    if (m_responseReadState == ResponseReadState::Waiting) {
        const auto firstBytes = QByteArrayView(m_resp).first(qMin<qsizetype>(5, m_resp.size()));
        const auto completeLength = std::any_of(firstBytes.begin(), firstBytes.end(), [](char byte) {
            return (uint8_t(byte) & g_varIntContinue) == 0;
        });
        if (!completeLength && firstBytes.size() < 5)
            return;
        auto res = readVarInt(m_resp);
        if (!res) {
            emitFail(res.error());
            return;
        }
        m_wantedRespLength = *res;
        if (m_wantedRespLength <= 0 || m_wantedRespLength > maxStatusResponse)
            return emitFail("Invalid status packet size");
        m_responseReadState = ResponseReadState::GotLength;
    }

    if (m_responseReadState == ResponseReadState::GotLength && m_resp.size() >= m_wantedRespLength) {
        m_resp.truncate(m_wantedRespLength);
        parseResponse();
    }
}

void McClient::parseResponse()
{
    qDebug() << "Received response successfully";

    const auto packetID = readVarInt(m_resp);
    if (!packetID) {
        emitFail(packetID.error());
        return;
    }
    if (*packetID != 0x00) {
        emitFail(QString("Packet ID doesn't match expected value (0x00 vs 0x%1)").arg(*packetID, 0, 16));
        return;
    }

    const auto length = readVarInt(m_resp);
    if (!length || *length != m_resp.size())
        return emitFail("Invalid status JSON size");

    // 'resp' should now be the JSON string
    QJsonParseError parseError;
    const QJsonDocument doc = QJsonDocument::fromJson(m_resp, &parseError);
    if (parseError.error != QJsonParseError::NoError || !doc.isObject()) {
        qDebug() << "Failed to parse JSON:" << parseError.errorString();
        emitFail(parseError.errorString());
        return;
    }
    emitSucceed(doc.object());
}

void McClient::writePacketToSocket(QByteArray& data)
{
    // we prefix the packet with its length
    QByteArray dataWithSize;
    writeVarInt(dataWithSize, static_cast<int32_t>(data.size()));
    dataWithSize.append(data);

    // write it to the socket
    m_socket.write(dataWithSize);
    m_socket.flush();

    data.clear();
}

void McClient::emitFail(const QString& error)
{
    if (m_responseReadState == ResponseReadState::Finished)
        return;
    m_responseReadState = ResponseReadState::Finished;
    emit failed(error);
    emit finished();
}

void McClient::emitSucceed(QJsonObject data)
{
    m_responseReadState = ResponseReadState::Finished;
    emit succeeded(std::move(data));
    emit finished();
}
